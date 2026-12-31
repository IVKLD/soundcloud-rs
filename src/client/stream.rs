use std::{pin::Pin, sync::Arc, time::Instant};

use bytes::Bytes;
use futures::StreamExt;
use reqwest::{
    StatusCode,
    header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, HeaderMap, RANGE},
};

use crate::{
    hls::{self, CachedPlaylist, PLAYLIST_CACHE_CAP, PLAYLIST_TTL, Playlist},
    models::{
        PRESET_ABR_SQ,
        client::Client,
        error::Error,
        response::{Stream as SoundCloudStream, StreamSource, StreamType, Track, Transcoding},
    },
};

pub struct StreamResponse {
    pub status: StatusCode,
    pub headers: HeaderMap,
    pub body: ByteStream,
}

pub type ByteStream = Pin<Box<dyn futures::Stream<Item = Result<Bytes, Error>> + Send>>;

impl Client {
    /// Stream a resolved stream source, proxying progressive or HLS media.
    pub async fn stream_source(
        &self,
        source: &StreamSource,
        range: Option<&str>,
    ) -> Result<StreamResponse, Error> {
        let client = self.streaming_client(source.proxy_url.as_deref()).await?;
        match source.stream_type {
            StreamType::Hls => {
                let playlist = self.cached_playlist(&client, &source.url).await?;
                hls::stream_playlist(&client, playlist, range).await
            }
            StreamType::Progressive => Self::stream_progressive(&client, &source.url, range).await,
            StreamType::Encrypted => Err(Error::DrmProtected),
            StreamType::None => Err(Error::NoPlayableStream),
        }
    }

    /// Resolve a track by ID and stream its media.
    pub async fn stream_track(
        &self,
        id: i64,
        range: Option<&str>,
    ) -> Result<StreamResponse, Error> {
        let track = self.get_track(id).await?;
        let source = self.stream_source_from_track(&track).await?;
        self.stream_source(&source, range).await
    }

    pub(crate) async fn stream_source_from_track(
        &self,
        track: &Track,
    ) -> Result<StreamSource, Error> {
        let (url, stream_type) = self.resolve_stream_from_track(track).await?;
        Ok(StreamSource {
            url,
            stream_type,
            proxy_url: self.current_proxy_url().await,
        })
    }

    async fn streaming_client(&self, proxy_url: Option<&str>) -> Result<reqwest::Client, Error> {
        self.ensure_proxy_refreshed().await?;
        let current = self.current_proxy_url().await;
        if proxy_url == current.as_deref() {
            Ok(self.http_client.read().await.clone())
        } else {
            Self::build_http_client(proxy_url)
        }
    }

    async fn cached_playlist(
        &self,
        client: &reqwest::Client,
        url: &str,
    ) -> Result<Arc<Playlist>, Error> {
        if let Some(playlist) = self.fresh_cached_playlist(url).await {
            return Ok(playlist);
        }
        let playlist = hls::fetch_playlist(client, url).await?;
        self.store_cached_playlist(url, playlist.clone()).await;
        Ok(playlist)
    }

    async fn fresh_cached_playlist(&self, url: &str) -> Option<Arc<Playlist>> {
        let mut cache = self.hls_playlist_cache.lock().await;
        let entry = cache.get(url)?;
        if entry.fetched_at.elapsed() < PLAYLIST_TTL {
            Some(entry.playlist.clone())
        } else {
            cache.remove(url);
            None
        }
    }

    async fn store_cached_playlist(&self, url: &str, playlist: Arc<Playlist>) {
        let now = Instant::now();
        let mut cache = self.hls_playlist_cache.lock().await;
        cache.retain(|_, entry| now.saturating_duration_since(entry.fetched_at) < PLAYLIST_TTL);
        cache.insert(
            url.to_string(),
            CachedPlaylist {
                playlist,
                fetched_at: now,
            },
        );
        if cache.len() > PLAYLIST_CACHE_CAP
            && let Some(oldest) = cache
                .iter()
                .min_by_key(|(_, entry)| entry.fetched_at)
                .map(|(key, _)| key.clone())
        {
            cache.remove(&oldest);
        }
    }

    async fn stream_progressive(
        client: &reqwest::Client,
        url: &str,
        range: Option<&str>,
    ) -> Result<StreamResponse, Error> {
        let mut request = client.get(url);
        if let Some(range) = range {
            request = request.header(RANGE, range);
        }
        let upstream = request.send().await?;
        let status = upstream.status();
        if !status.is_success() && status.as_u16() != 416 {
            return Err(Error::UpstreamStatus(status.as_u16()));
        }
        let mut headers = HeaderMap::new();
        for name in [CONTENT_TYPE, CONTENT_LENGTH, CONTENT_RANGE, ACCEPT_RANGES] {
            if let Some(value) = upstream.headers().get(&name) {
                headers.insert(name, value.clone());
            }
        }
        let body = upstream
            .bytes_stream()
            .map(|chunk| chunk.map_err(Error::Http))
            .boxed();
        Ok(StreamResponse {
            status,
            headers,
            body,
        })
    }

    /// Resolve stream URL and type from an already-fetched Track without re-fetching it.
    pub async fn resolve_stream_from_track(
        &self,
        track: &Track,
    ) -> Result<(String, StreamType), Error> {
        let transcodings = track
            .media
            .as_ref()
            .and_then(|m| m.transcodings.as_ref())
            .ok_or(Error::MissingTranscodings)?;

        let (previews, full): (Vec<_>, Vec<_>) = transcodings
            .iter()
            .partition(|t| t.snipped.unwrap_or(false));
        let mut last_err = None;
        let mut saw_drm = false;
        for t in full.into_iter().chain(previews) {
            if t.preset.as_deref() == Some(PRESET_ABR_SQ) {
                continue;
            }
            let Some(protocol) = t.format.as_ref().and_then(|f| f.protocol.clone()) else {
                continue;
            };
            if protocol.is_encrypted() {
                saw_drm = true;
                continue;
            }
            if !protocol.is_playable() {
                continue;
            }

            match self.resolve_transcoding_url(t).await {
                Ok(url) => return Ok((url, protocol)),
                Err(e) => last_err = Some(e),
            }
        }

        if saw_drm {
            return Err(Error::DrmProtected);
        }
        Err(last_err.unwrap_or(Error::NoPlayableStream))
    }

    /// Resolve stream URL and type by track ID.
    pub async fn resolve_stream(&self, id: i64) -> Result<(String, StreamType), Error> {
        let track = self.get_track(id).await?;
        self.resolve_stream_from_track(&track).await
    }

    async fn resolve_transcoding_url(&self, transcoding: &Transcoding) -> Result<String, Error> {
        let path = transcoding
            .url
            .as_ref()
            .ok_or(Error::MissingTranscodingUrl)?;
        let (stream, _): (SoundCloudStream, _) = self.get_json(path, None, None::<&()>).await?;
        stream.url.ok_or(Error::MissingStreamUrl)
    }
}

#[cfg(test)]
mod tests;
