use std::{net::SocketAddr, pin::Pin, sync::Arc, time::Duration};

use futures::{Future, StreamExt};
use reqwest::{StatusCode, header::HeaderMap};
use tokio::{
    io::{AsyncReadExt, AsyncWriteExt},
    net::TcpStream,
    sync::oneshot,
};

use crate::{Client, RetryConfig, client::StreamResponse};

type ReplyFuture = Pin<Box<dyn Future<Output = MockReply> + Send>>;

pub(crate) struct MockRequest {
    pub(crate) path: String,
    headers: Vec<(String, String)>,
}

impl MockRequest {
    #[allow(dead_code)]
    pub(crate) fn header(&self, name: &str) -> Option<&str> {
        self.headers
            .iter()
            .find(|(key, _)| key.eq_ignore_ascii_case(name))
            .map(|(_, value)| value.as_str())
    }
}

pub(crate) struct MockReply {
    pub(crate) status: u16,
    pub(crate) headers: Vec<(String, String)>,
    pub(crate) body: MockBody,
}

pub(crate) struct MockBody {
    pub(crate) chunks: Vec<Vec<u8>>,
    pub(crate) chunk_delay: Duration,
    pub(crate) gate_after_first: Option<oneshot::Receiver<()>>,
}

impl MockReply {
    pub(crate) fn new(status: u16, body: impl Into<Vec<u8>>) -> Self {
        Self {
            status,
            headers: Vec::new(),
            body: MockBody {
                chunks: vec![body.into()],
                chunk_delay: Duration::ZERO,
                gate_after_first: None,
            },
        }
    }

    pub(crate) fn with_header(mut self, name: &str, value: impl ToString) -> Self {
        self.headers.push((name.to_string(), value.to_string()));
        self
    }
}

impl MockBody {
    fn total_len(&self) -> usize {
        self.chunks.iter().map(Vec::len).sum()
    }

    async fn write_to(self, socket: &mut TcpStream) {
        let MockBody {
            chunks,
            chunk_delay,
            mut gate_after_first,
        } = self;
        let last_index = chunks.len().saturating_sub(1);
        for (index, chunk) in chunks.into_iter().enumerate() {
            if !chunk.is_empty() && socket.write_all(&chunk).await.is_err() {
                return;
            }
            if socket.flush().await.is_err() {
                return;
            }
            if index == 0
                && let Some(release) = gate_after_first.take()
            {
                let _ = release.await;
            }
            if index < last_index && !chunk_delay.is_zero() {
                tokio::time::sleep(chunk_delay).await;
            }
        }
    }
}

async fn read_request(socket: &mut TcpStream) -> MockRequest {
    let raw = read_raw_request(socket).await;
    let mut lines = raw.lines();
    let path = lines
        .next()
        .and_then(|line| line.split_whitespace().nth(1))
        .unwrap_or("")
        .to_string();
    let headers = lines
        .filter_map(|line| {
            let (name, value) = line.split_once(':')?;
            Some((name.trim().to_string(), value.trim().to_string()))
        })
        .collect();
    MockRequest { path, headers }
}

async fn read_raw_request(socket: &mut TcpStream) -> String {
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

async fn write_reply(socket: &mut TcpStream, reply: MockReply) {
    let MockReply {
        status,
        headers,
        body,
    } = reply;
    let has_content_length = headers
        .iter()
        .any(|(name, _)| name.eq_ignore_ascii_case("content-length"));
    let mut head = format!("HTTP/1.1 {status} Status\r\n");
    if !has_content_length {
        head.push_str(&format!("Content-Length: {}\r\n", body.total_len()));
    }
    for (name, value) in headers {
        head.push_str(&format!("{name}: {value}\r\n"));
    }
    head.push_str("Connection: close\r\n\r\n");
    if socket.write_all(head.as_bytes()).await.is_err() {
        return;
    }
    body.write_to(socket).await;
    let _ = socket.shutdown().await;
}

pub(crate) async fn mock_server<F>(handler: F) -> (SocketAddr, tokio::task::JoinHandle<()>)
where
    F: Fn(MockRequest) -> ReplyFuture + Send + Sync + 'static,
{
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let handler = Arc::new(handler);
    let task = tokio::spawn(async move {
        while let Ok((mut socket, _)) = listener.accept().await {
            let handler = handler.clone();
            tokio::spawn(async move {
                let request = read_request(&mut socket).await;
                let reply = handler(request).await;
                write_reply(&mut socket, reply).await;
            });
        }
    });
    (addr, task)
}

pub(crate) async fn collect_response(response: StreamResponse) -> (StatusCode, HeaderMap, Vec<u8>) {
    let status = response.status;
    let headers = response.headers;
    let mut stream = response.body;
    let mut body = Vec::new();
    while let Some(item) = stream.next().await {
        body.extend_from_slice(&item.expect("body chunk"));
    }
    (status, headers, body)
}

pub(crate) async fn soundcloud_client() -> Client {
    Client::new_with_options(Some("test-client-id".into()), RetryConfig::default(), None)
        .await
        .expect("client")
}
