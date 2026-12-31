use std::{
    future::Future,
    net::SocketAddr,
    pin::Pin,
    sync::{Arc, Mutex},
    time::Duration,
};

use futures::StreamExt;
use reqwest::{StatusCode, header::HeaderMap};
use tokio::io::{AsyncReadExt, AsyncWriteExt};

use super::{
    fetch::{parse_content_range_total, probe_segment_size},
    playlist::{Playlist, Segment},
};
use crate::client::StreamResponse;

mod behavior;
mod chunked;
mod fmp4;
mod fmp4_mehd;
mod playlist;
mod progressive;

type ReplyFuture = Pin<Box<dyn Future<Output = (u16, Vec<u8>)> + Send>>;

async fn read_request(socket: &mut tokio::net::TcpStream) -> String {
    let mut buf = Vec::new();
    let mut chunk = [0u8; 1024];
    loop {
        let n = socket.read(&mut chunk).await.unwrap();
        if n == 0 {
            break;
        }
        buf.extend_from_slice(&chunk[..n]);
        if buf.windows(4).any(|w| w == b"\r\n\r\n") {
            break;
        }
    }
    String::from_utf8_lossy(&buf).into_owned()
}

async fn write_response(socket: &mut tokio::net::TcpStream, response: &str) {
    socket.write_all(response.as_bytes()).await.unwrap();
    socket.shutdown().await.unwrap();
}

async fn mock_server<F>(handler: F) -> (SocketAddr, tokio::task::JoinHandle<()>)
where
    F: Fn(String) -> ReplyFuture + Send + Sync + 'static,
{
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);
    let task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let handler = handler.clone();
            tokio::spawn(async move {
                let request = read_request(&mut socket).await;
                let (status, body) = handler(request).await;
                let headers = format!(
                    "HTTP/1.1 {status} Status\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                    body.len()
                );
                let mut bytes = headers.into_bytes();
                bytes.extend_from_slice(&body);
                let _ = socket.write_all(&bytes).await;
                let _ = socket.shutdown().await;
            });
        }
    });
    (addr, task)
}

fn request_path(request: &str) -> String {
    request
        .lines()
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("")
        .to_string()
}

fn segment_index(path: &str) -> Option<usize> {
    path.strip_prefix("/seg")?
        .strip_suffix(".m4s")?
        .parse()
        .ok()
}

fn ranged_playlist(addr: SocketAddr, payloads: &[Vec<u8>]) -> Playlist {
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

async fn collect_response(response: StreamResponse) -> (StatusCode, HeaderMap, Vec<u8>) {
    let status = response.status;
    let headers = response.headers;
    let mut stream = response.body;
    let mut body = Vec::new();
    while let Some(item) = stream.next().await {
        body.extend_from_slice(&item.expect("body chunk"));
    }
    (status, headers, body)
}

fn test_client() -> reqwest::Client {
    reqwest::Client::builder().no_proxy().build().unwrap()
}

fn requested_segments(requests: &Arc<Mutex<Vec<String>>>) -> Vec<usize> {
    let mut requested: Vec<usize> = requests
        .lock()
        .unwrap()
        .iter()
        .map(|path| segment_index(path).expect("segment index"))
        .collect();
    requested.sort_unstable();
    requested
}

async fn spawn_chunked_server(
    payload: Vec<u8>,
    chunk_size: usize,
    content_type: Option<&'static str>,
) -> (SocketAddr, tokio::task::JoinHandle<()>) {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let _ = read_request(&mut socket).await;
        let content_type = content_type
            .map(|value| format!("Content-Type: {value}\r\n"))
            .unwrap_or_default();
        let headers = format!(
            "HTTP/1.1 200 OK\r\n{content_type}Content-Length: {}\r\nConnection: close\r\n\r\n",
            payload.len()
        );
        if socket.write_all(headers.as_bytes()).await.is_err() {
            return;
        }
        for chunk in payload.chunks(chunk_size) {
            if socket.write_all(chunk).await.is_err() {
                break;
            }
            let _ = socket.flush().await;
            tokio::time::sleep(Duration::from_millis(2)).await;
        }
        let _ = socket.shutdown().await;
    });
    (addr, server)
}

#[test]
fn parse_content_range_total_handles_valid_and_invalid_headers() {
    assert_eq!(parse_content_range_total("bytes 0-0/761"), Some(761));
    assert_eq!(
        parse_content_range_total("  BYTES   0-0/122771  "),
        Some(122771)
    );
    assert_eq!(parse_content_range_total("bytes */42"), Some(42));
    for invalid in [
        "",
        "bytes 0-0/0",
        "items 0-0/10",
        "bytes 0-0/-5",
        "bytes 0-0",
        "bytes 0-0/10 extra",
    ] {
        assert_eq!(parse_content_range_total(invalid), None);
    }
}

#[tokio::test]
async fn probe_segment_size_uses_content_range_or_content_length() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let _ = read_request(&mut socket).await;
        write_response(
            &mut socket,
            "HTTP/1.1 206 Partial Content\r\nContent-Range: bytes 0-0/122771\r\nContent-Length: 1\r\nConnection: close\r\n\r\nx",
        )
        .await;
        let (mut socket, _) = listener.accept().await.unwrap();
        let _ = read_request(&mut socket).await;
        write_response(
            &mut socket,
            "HTTP/1.1 200 OK\r\nContent-Length: 761\r\nConnection: close\r\n\r\n",
        )
        .await;
    });
    let client = test_client();
    let base = format!("http://{addr}");
    assert_eq!(
        probe_segment_size(&client, &format!("{base}/segment.m4s")).await,
        Some(122771)
    );
    assert_eq!(
        probe_segment_size(&client, &format!("{base}/init.mp4")).await,
        Some(761)
    );
    server.await.unwrap();
}
