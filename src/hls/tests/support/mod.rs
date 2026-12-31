use std::{
    net::SocketAddr,
    sync::{Arc, Mutex},
    time::Duration,
};

use tokio::sync::oneshot;

use crate::hls::{Playlist, Segment};

mod fmp4;
mod http;

pub(super) use fmp4::{
    box_offset, count_box, find_box, init_segment, init_without_mehd, mp4_box, read_u32, read_u64,
};
use http::MockBody;
pub(super) use http::{MockReply, collect_response, mock_server, soundcloud_client};

impl MockReply {
    pub(super) fn chunked(payload: Vec<u8>, chunk_size: usize, delay: Duration) -> Self {
        let chunks = payload
            .chunks(chunk_size.max(1))
            .map(<[u8]>::to_vec)
            .collect();
        Self {
            status: 200,
            headers: Vec::new(),
            body: MockBody {
                chunks,
                chunk_delay: delay,
                gate_after_first: None,
            },
        }
    }

    pub(super) fn gated(first: Vec<u8>, rest: Vec<u8>, release: oneshot::Receiver<()>) -> Self {
        Self {
            status: 200,
            headers: Vec::new(),
            body: MockBody {
                chunks: vec![first, rest],
                chunk_delay: Duration::ZERO,
                gate_after_first: Some(release),
            },
        }
    }
}

pub(super) fn test_client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

pub(super) fn segment_index(path: &str) -> Option<usize> {
    path.strip_prefix("/seg")?
        .strip_suffix(".m4s")?
        .parse()
        .ok()
}

pub(super) fn ranged_playlist(addr: SocketAddr, payloads: &[Vec<u8>]) -> Playlist {
    let mut offset = 0u64;
    let segments = payloads
        .iter()
        .enumerate()
        .map(|(index, payload)| {
            let size = payload.len() as u64;
            let range = Some((offset, offset + size - 1));
            offset += size;
            Segment {
                url: format!("http://{addr}/seg{index}.m4s"),
                byte_range: range,
                upstream_range: None,
            }
        })
        .collect();
    Playlist {
        segments,
        total_size: Some(offset),
        duration_seconds: None,
    }
}

pub(super) fn requested_segments(requests: &Arc<Mutex<Vec<String>>>) -> Vec<usize> {
    let mut requested: Vec<usize> = requests
        .lock()
        .unwrap()
        .iter()
        .map(|path| segment_index(path).expect("segment index"))
        .collect();
    requested.sort_unstable();
    requested
}

pub(super) async fn spawn_chunked_server(
    payload: Vec<u8>,
    chunk_size: usize,
    content_type: Option<&'static str>,
) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    mock_server(move |_| {
        let payload = payload.clone();
        Box::pin(async move {
            let reply = MockReply::chunked(payload, chunk_size, Duration::from_millis(2));
            match content_type {
                Some(content_type) => reply.with_header("Content-Type", content_type),
                None => reply,
            }
        })
    })
    .await
}
