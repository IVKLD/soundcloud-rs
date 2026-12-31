use std::{pin::Pin, sync::Arc};

use bytes::Bytes;
use futures::{Stream, StreamExt, stream::BoxStream};
use reqwest::{
    Client, StatusCode,
    header::{
        ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE, HeaderMap, HeaderValue, RANGE,
        USER_AGENT,
    },
};

use super::{
    DEFAULT_USER_AGENT, PREFETCH_CONCURRENCY,
    fmp4::prepare_first_segment,
    playlist::{ByteRange, Playlist},
};
use crate::{client::StreamResponse, models::error::Error};

type ChunkStream = BoxStream<'static, Result<Bytes, Error>>;

fn empty_body() -> Pin<Box<dyn Stream<Item = Result<Bytes, Error>> + Send>> {
    Box::pin(futures::stream::empty())
}

fn map_stream_error(err: reqwest::Error) -> Error {
    if err
        .status()
        .is_some_and(|status| status.as_u16() == 403 || status.as_u16() == 401)
    {
        Error::HlsStreamExpired
    } else {
        Error::Http(err)
    }
}

async fn open_segment(client: Client, playlist: Arc<Playlist>, index: usize) -> ChunkStream {
    let segment = &playlist.segments[index];
    let mut request = client
        .get(&segment.url)
        .header(USER_AGENT, DEFAULT_USER_AGENT);
    if let Some((start, end)) = segment.upstream_range {
        request = request.header(RANGE, format!("bytes={start}-{end}"));
    }
    let body = match request.send().await.and_then(|r| r.error_for_status()) {
        Ok(response) => response
            .bytes_stream()
            .filter_map(|item| async move {
                match item {
                    Ok(chunk) if chunk.is_empty() => None,
                    Ok(chunk) => Some(Ok(chunk)),
                    Err(err) => Some(Err(map_stream_error(err))),
                }
            })
            .boxed(),
        Err(err) => futures::stream::once(async move { Err(map_stream_error(err)) }).boxed(),
    };
    body.chain(futures::stream::once(std::future::ready(Ok(Bytes::new()))))
        .boxed()
}

fn segment_chunks(client: Client, playlist: Arc<Playlist>, indices: Vec<usize>) -> ChunkStream {
    futures::stream::iter(indices)
        .map(move |index| open_segment(client.clone(), playlist.clone(), index))
        .buffered(PREFETCH_CONCURRENCY)
        .flatten()
        .boxed()
}

struct SliceStream {
    source: ChunkStream,
    offset: u64,
    range: Option<(u64, u64)>,
}

impl SliceStream {
    fn into_stream(self) -> Pin<Box<dyn Stream<Item = Result<Bytes, Error>> + Send>> {
        Box::pin(futures::stream::unfold(self, |mut state| async move {
            loop {
                if state.range.is_some_and(|(_, end)| state.offset > end) {
                    return None;
                }
                let chunk = match state.source.next().await {
                    Some(Ok(chunk)) => chunk,
                    Some(Err(err)) => return Some((Err(err), state)),
                    None => return None,
                };
                if chunk.is_empty() {
                    continue;
                }
                let start = state.offset;
                let end = start + chunk.len() as u64;
                state.offset = end;
                let Some((range_start, range_end)) = state.range else {
                    return Some((Ok(chunk), state));
                };
                if end <= range_start || start > range_end {
                    continue;
                }
                let from = range_start.saturating_sub(start) as usize;
                let to = ((range_end + 1).min(end) - start) as usize;
                if from < to {
                    return Some((Ok(chunk.slice(from..to)), state));
                }
            }
        }))
    }
}

fn header_value(value: impl ToString) -> Result<HeaderValue, Error> {
    HeaderValue::from_str(&value.to_string())
        .map_err(|e| Error::Other(format!("Invalid header value: {e}")))
}

pub(crate) async fn stream_playlist(
    client: &Client,
    playlist: Arc<Playlist>,
    range_header: Option<&str>,
) -> Result<StreamResponse, Error> {
    let (req_range, status) = match playlist.total_size {
        Some(total) => match ByteRange::parse(range_header, total) {
            ByteRange::Partial(start, end) => (Some((start, end)), StatusCode::PARTIAL_CONTENT),
            ByteRange::Unsatisfiable => {
                let mut headers = HeaderMap::new();
                headers.insert(CONTENT_RANGE, header_value(format!("bytes */{total}"))?);
                return Ok(StreamResponse {
                    status: StatusCode::RANGE_NOT_SATISFIABLE,
                    headers,
                    body: empty_body(),
                });
            }
            ByteRange::Full => (None, StatusCode::OK),
        },
        None => (None, StatusCode::OK),
    };

    let mp4_segments = playlist.segments.iter().any(|segment| {
        url::Url::parse(&segment.url).is_ok_and(|url| {
            let path = url.path().to_ascii_lowercase();
            path.ends_with(".m4s") || path.ends_with(".mp4")
        })
    });

    let segment_indices: Vec<usize> = playlist
        .segments
        .iter()
        .enumerate()
        .filter(|(_, segment)| {
            req_range.is_none_or(|(start, end)| {
                segment
                    .byte_range
                    .is_some_and(|(seg_start, seg_end)| seg_end >= start && seg_start <= end)
            })
        })
        .map(|(index, _)| index)
        .collect();
    let initial_offset = segment_indices
        .first()
        .and_then(|&index| playlist.segments[index].byte_range)
        .map_or(0, |(start, _)| start);

    let mut source = segment_chunks(client.clone(), playlist.clone(), segment_indices);
    let first = match source.next().await {
        Some(Ok(chunk)) => (!chunk.is_empty()).then_some(chunk),
        Some(Err(err)) => return Err(err),
        None => None,
    };
    let (first, leftover) = match first {
        Some(chunk)
            if initial_offset == 0
                && let Some(duration) = playlist.duration_seconds =>
        {
            let (prepared, leftover) = prepare_first_segment(chunk, &mut source, duration).await?;
            (Some(prepared), leftover)
        }
        other => (other, None),
    };
    let source = match (first, leftover) {
        (Some(chunk), leftover) => {
            let rest = leftover.into_iter().map(Ok::<Bytes, Error>);
            futures::stream::once(async move { Ok(chunk) })
                .chain(futures::stream::iter(rest))
                .chain(source)
                .boxed()
        }
        (None, _) => source,
    };

    let total = playlist.total_size;
    let mut headers = HeaderMap::new();
    headers.insert(
        CONTENT_TYPE,
        HeaderValue::from_static(if mp4_segments {
            "audio/mp4"
        } else {
            "audio/mpeg"
        }),
    );
    headers.insert(
        ACCEPT_RANGES,
        HeaderValue::from_static(if total.is_some() { "bytes" } else { "none" }),
    );
    if let Some((start, end)) = req_range {
        headers.insert(CONTENT_LENGTH, header_value(end - start + 1)?);
        if let Some(total) = total {
            headers.insert(
                CONTENT_RANGE,
                header_value(format!("bytes {start}-{end}/{total}"))?,
            );
        }
    } else if let Some(total) = total {
        headers.insert(CONTENT_LENGTH, header_value(total)?);
    }
    let state = SliceStream {
        source,
        offset: initial_offset,
        range: req_range,
    };
    Ok(StreamResponse {
        status,
        headers,
        body: state.into_stream(),
    })
}
