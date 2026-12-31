use std::net::SocketAddr;

use futures::StreamExt;
use reqwest::{
    StatusCode,
    header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, CONTENT_TYPE},
};
use tokio::io::AsyncWriteExt;

use super::{read_request, request_path};
use crate::{Client, RetryConfig, StreamResponse, StreamSource, StreamType, models::error::Error};

fn header_value(request: &str, name: &str) -> Option<String> {
    request.lines().find_map(|line| {
        let (key, value) = line.split_once(':')?;
        key.trim()
            .eq_ignore_ascii_case(name)
            .then(|| value.trim().to_string())
    })
}

async fn spawn_progressive_server() -> SocketAddr {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            tokio::spawn(async move {
                let request = read_request(&mut socket).await;
                let path = request_path(&request);
                let range = header_value(&request, "range");
                let (status, headers, body): (u16, Vec<(&str, String)>, Vec<u8>) =
                    match path.as_str() {
                        "/audio" if range.as_deref() == Some("bytes=2-5") => (
                            206,
                            vec![
                                ("Content-Type", "audio/mpeg".into()),
                                ("Content-Length", "4".into()),
                                ("Content-Range", "bytes 2-5/10".into()),
                                ("Accept-Ranges", "bytes".into()),
                            ],
                            b"2345".to_vec(),
                        ),
                        "/audio" => (
                            200,
                            vec![
                                ("Content-Type", "audio/mpeg".into()),
                                ("Content-Length", "10".into()),
                                ("Accept-Ranges", "bytes".into()),
                            ],
                            b"0123456789".to_vec(),
                        ),
                        "/unsatisfiable" => (
                            416,
                            vec![
                                ("Content-Range", "bytes */10".into()),
                                ("Content-Length", "0".into()),
                            ],
                            Vec::new(),
                        ),
                        _ => (404, vec![("Content-Length", "0".into())], Vec::new()),
                    };
                let mut raw = format!("HTTP/1.1 {status} Status\r\nConnection: close\r\n");
                for (name, value) in headers {
                    raw.push_str(&format!("{name}: {value}\r\n"));
                }
                raw.push_str("\r\n");
                let mut bytes = raw.into_bytes();
                bytes.extend_from_slice(&body);
                let _ = socket.write_all(&bytes).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    addr
}

async fn soundcloud_client() -> Client {
    Client::new_with_options(Some("test-client-id".into()), RetryConfig::default(), None)
        .await
        .expect("client")
}

fn progressive(url: String) -> StreamSource {
    StreamSource {
        url,
        stream_type: StreamType::Progressive,
        proxy_url: None,
    }
}

async fn response_body(response: StreamResponse) -> Vec<u8> {
    let mut stream = response.body;
    let mut body = Vec::new();
    while let Some(item) = stream.next().await {
        body.extend_from_slice(&item.expect("body chunk"));
    }
    body
}

#[tokio::test]
async fn progressive_proxy_forwards_full_response() {
    let addr = spawn_progressive_server().await;
    let client = soundcloud_client().await;
    let full = client
        .stream_source(&progressive(format!("http://{addr}/audio")), None)
        .await
        .expect("full response");
    assert_eq!(full.status, StatusCode::OK);
    assert_eq!(
        full.headers
            .get(CONTENT_TYPE)
            .and_then(|value| value.to_str().ok()),
        Some("audio/mpeg")
    );
    assert_eq!(
        full.headers
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok()),
        Some("10")
    );
    assert_eq!(
        full.headers
            .get(ACCEPT_RANGES)
            .and_then(|value| value.to_str().ok()),
        Some("bytes")
    );
    assert_eq!(response_body(full).await, b"0123456789");
}

#[tokio::test]
async fn progressive_proxy_forwards_range_response() {
    let addr = spawn_progressive_server().await;
    let client = soundcloud_client().await;
    let partial = client
        .stream_source(
            &progressive(format!("http://{addr}/audio")),
            Some("bytes=2-5"),
        )
        .await
        .expect("partial response");
    assert_eq!(partial.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        partial
            .headers
            .get(CONTENT_LENGTH)
            .and_then(|value| value.to_str().ok()),
        Some("4")
    );
    assert_eq!(
        partial
            .headers
            .get(CONTENT_RANGE)
            .and_then(|value| value.to_str().ok()),
        Some("bytes 2-5/10")
    );
    assert_eq!(response_body(partial).await, b"2345");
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
