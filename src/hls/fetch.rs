use std::sync::Arc;

use futures::StreamExt;
use reqwest::{
    Client, StatusCode,
    header::{CONTENT_RANGE, RANGE, USER_AGENT},
};

use super::{DEFAULT_USER_AGENT, PROBE_CONCURRENCY, playlist::Playlist};
use crate::models::error::Error;

pub(crate) fn parse_content_range_total(value: &str) -> Option<u64> {
    let mut parts = value.split_whitespace();
    if !parts.next()?.eq_ignore_ascii_case("bytes") {
        return None;
    }
    let (_, total) = parts.next()?.split_once('/')?;
    if parts.next().is_some() {
        return None;
    }
    total.trim().parse::<u64>().ok().filter(|&total| total > 0)
}

pub(crate) async fn probe_segment_size(client: &Client, url: &str) -> Option<u64> {
    let response = client
        .get(url)
        .header(USER_AGENT, DEFAULT_USER_AGENT)
        .header(RANGE, "bytes=0-0")
        .send()
        .await
        .ok()?;
    if !response.status().is_success() {
        return None;
    }
    let total = response
        .headers()
        .get(CONTENT_RANGE)
        .and_then(|value| value.to_str().ok())
        .and_then(parse_content_range_total);
    if let Some(total) = total {
        return Some(total);
    }
    if response.status().as_u16() == 200 {
        return response.content_length().filter(|&size| size > 0);
    }
    None
}

async fn probe_segment_ranges(client: &Client, playlist: &mut Playlist) {
    if playlist.segments.is_empty() {
        return;
    }
    let urls: Vec<String> = playlist
        .segments
        .iter()
        .map(|segment| segment.url.clone())
        .collect();
    let sizes: Option<Vec<u64>> = futures::stream::iter(urls)
        .map(|url| {
            let client = client.clone();
            async move { probe_segment_size(&client, &url).await }
        })
        .buffered(PROBE_CONCURRENCY)
        .collect::<Vec<_>>()
        .await
        .into_iter()
        .collect();
    let Some(sizes) = sizes else {
        return;
    };
    let mut offset = 0u64;
    for (segment, size) in playlist.segments.iter_mut().zip(sizes) {
        segment.byte_range = Some((offset, offset + size - 1));
        segment.upstream_range = None;
        offset += size;
    }
    playlist.total_size = Some(offset);
}

async fn fetch_manifest(client: &Client, url: &str) -> Result<String, Error> {
    let response = client
        .get(url)
        .header(USER_AGENT, DEFAULT_USER_AGENT)
        .send()
        .await?;
    let status = response.status();
    if status == StatusCode::UNAUTHORIZED || status == StatusCode::FORBIDDEN {
        return Err(Error::HlsStreamExpired);
    }
    if !status.is_success() {
        return Err(Error::UpstreamStatus(status.as_u16()));
    }
    Ok(response.text().await?)
}

pub(crate) async fn fetch_playlist(client: &Client, url: &str) -> Result<Arc<Playlist>, Error> {
    let manifest = fetch_manifest(client, url).await?;
    let mut playlist = Playlist::parse(&manifest, url)?;
    if let Some(nested) = playlist.single_nested_playlist_url() {
        let manifest = fetch_manifest(client, nested).await?;
        playlist = Playlist::parse(&manifest, nested)?;
    }
    if playlist.total_size.is_none() {
        probe_segment_ranges(client, &mut playlist).await;
    }
    Ok(Arc::new(playlist))
}
