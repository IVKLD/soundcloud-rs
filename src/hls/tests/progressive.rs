use std::net::SocketAddr;

use reqwest::{
    StatusCode,
    header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE},
};

use super::support::{MockReply, collect_response, mock_server, soundcloud_client};
use crate::{StreamSource, StreamType, models::error::Error};

async fn spawn_progressive_server() -> SocketAddr {
    let (addr, _server) = mock_server(|request| {
        Box::pin(async move {
            let range = request.header("range");
            match request.path.as_str() {
                "/audio" if range == Some("bytes=2-5") => MockReply::new(206, b"2345".to_vec())
                    .with_header("Content-Type", "audio/mpeg")
                    .with_header("Content-Range", "bytes 2-5/10")
                    .with_header("Accept-Ranges", "bytes"),
                "/audio" => MockReply::new(200, b"0123456789".to_vec())
                    .with_header("Content-Type", "audio/mpeg")
                    .with_header("Accept-Ranges", "bytes"),
                "/unsatisfiable" => {
                    MockReply::new(416, Vec::new()).with_header("Content-Range", "bytes */10")
                }
                _ => MockReply::new(404, Vec::new()),
            }
        })
    })
    .await;
    addr
}

fn progressive(url: String) -> StreamSource {
    StreamSource {
        url,
        stream_type: StreamType::Progressive,
        proxy_url: None,
    }
}

#[tokio::test]
async fn progressive_proxy_forwards_full_response() {
    let addr = spawn_progressive_server().await;
    let client = soundcloud_client().await;
    let response = client
        .stream_source(&progressive(format!("http://{addr}/audio")), None)
        .await
        .expect("full response");
    let (status, headers, body) = collect_response(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("audio/mpeg")
    );
    assert_eq!(
        headers
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok()),
        Some("10")
    );
    assert_eq!(
        headers
            .get(ACCEPT_RANGES)
            .and_then(|value| value.to_str().ok()),
        Some("bytes")
    );
    assert_eq!(body, b"0123456789");
}

#[tokio::test]
async fn progressive_proxy_forwards_range_response() {
    let addr = spawn_progressive_server().await;
    let client = soundcloud_client().await;
    let response = client
        .stream_source(
            &progressive(format!("http://{addr}/audio")),
            Some("bytes=2-5"),
        )
        .await
        .expect("partial response");
    let (status, headers, body) = collect_response(response).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        headers
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok()),
        Some("4")
    );
    assert_eq!(
        headers
            .get(CONTENT_RANGE)
            .and_then(|value| value.to_str().ok()),
        Some("bytes 2-5/10")
    );
    assert_eq!(body, b"2345");
}

#[tokio::test]
async fn progressive_proxy_passes_through_unsatisfiable_range() {
    let addr = spawn_progressive_server().await;
    let client = soundcloud_client().await;
    let response = client
        .stream_source(
            &progressive(format!("http://{addr}/unsatisfiable")),
            Some("bytes=50-60"),
        )
        .await
        .expect("416 passthrough");
    assert_eq!(response.status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(
        response
            .headers
            .get(CONTENT_RANGE)
            .and_then(|value| value.to_str().ok()),
        Some("bytes */10")
    );
}

#[tokio::test]
async fn progressive_proxy_maps_upstream_error_status() {
    let addr = spawn_progressive_server().await;
    let client = soundcloud_client().await;
    let err = client
        .stream_source(&progressive(format!("http://{addr}/missing")), None)
        .await
        .err()
        .expect("expected upstream error");
    assert!(matches!(err, Error::UpstreamStatus(404)));
}
