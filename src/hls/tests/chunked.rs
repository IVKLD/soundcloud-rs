use std::{
    sync::{Arc, Mutex},
    time::Duration,
};

use bytes::Bytes;
use futures::StreamExt;
use reqwest::{
    StatusCode,
    header::{CONTENT_LENGTH, CONTENT_RANGE},
};

use super::support::{MockReply, collect_response, mock_server, spawn_chunked_server, test_client};
use crate::hls::{Playlist, Segment, stream_playlist};

#[tokio::test]
async fn streams_segment_chunks_before_download_completes() {
    let first = Bytes::from_static(b"0123456789abcdef");
    let second = Bytes::from_static(b"ghijklmnopqrstuv");
    let (release_tx, release_rx) = tokio::sync::oneshot::channel::<()>();
    let release = Arc::new(Mutex::new(Some(release_rx)));
    let (addr, server) = {
        let first = first.clone();
        let second = second.clone();
        let release = release.clone();
        mock_server(move |_| {
            let first = first.clone();
            let second = second.clone();
            let release = release.lock().unwrap().take().expect("single request");
            Box::pin(async move {
                MockReply::gated(first.to_vec(), second.to_vec(), release)
                    .with_header("Content-Type", "audio/mpeg")
            })
        })
        .await
    };
    let playlist = Arc::new(Playlist {
        segments: vec![Segment {
            url: format!("http://{addr}/track.mp3"),
            byte_range: None,
            upstream_range: None,
        }],
        total_size: None,
        duration_seconds: None,
    });
    let response = tokio::time::timeout(
        Duration::from_secs(5),
        stream_playlist(&test_client(), playlist, None),
    )
    .await
    .expect("response should not wait for the whole segment")
    .unwrap();
    assert_eq!(response.status, StatusCode::OK);
    let mut stream = response.body;
    let mut received = Vec::new();
    while received.len() < first.len() {
        let item = tokio::time::timeout(Duration::from_secs(5), stream.next())
            .await
            .expect("first bytes should arrive before the rest is sent")
            .expect("body item")
            .expect("body chunk");
        received.extend_from_slice(&item);
    }
    assert_eq!(received, first);
    release_tx.send(()).unwrap();
    while let Some(item) = stream.next().await {
        received.extend_from_slice(&item.expect("remaining body chunk"));
    }
    let mut expected = first.to_vec();
    expected.extend_from_slice(&second);
    assert_eq!(received, expected);
    server.abort();
}

#[tokio::test]
async fn range_slices_across_chunked_segment_http_boundaries() {
    let payload: Vec<u8> = (0u8..40).collect();
    let total = payload.len();
    let (addr, server) = spawn_chunked_server(payload.clone(), 6, Some("audio/mpeg")).await;
    let playlist = Arc::new(Playlist {
        segments: vec![Segment {
            url: format!("http://{addr}/segment.mp3"),
            byte_range: Some((0, total as u64 - 1)),
            upstream_range: None,
        }],
        total_size: Some(total as u64),
        duration_seconds: None,
    });
    let response = stream_playlist(&test_client(), playlist, Some("bytes=4-19"))
        .await
        .unwrap();
    let (status, headers, body) = collect_response(response).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        headers.get(CONTENT_RANGE).unwrap().to_str().unwrap(),
        "bytes 4-19/40"
    );
    assert_eq!(headers.get(CONTENT_LENGTH).unwrap().to_str().unwrap(), "16");
    assert_eq!(body, payload[4..=19]);
    server.abort();
}
