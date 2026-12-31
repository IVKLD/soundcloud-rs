use futures::StreamExt;
use reqwest::StatusCode;
use soundcloud_rs::{ByteStream, Error, Identifier, StreamSource, StreamType, response::Track};

use crate::mock::{MockReply, mock_server, offline_client};

fn header<'a>(headers: &'a reqwest::header::HeaderMap, name: &str) -> Option<&'a str> {
    headers.get(name).and_then(|value| value.to_str().ok())
}

async fn collect_body(mut body: ByteStream) -> Vec<u8> {
    let mut bytes = Vec::new();
    while let Some(chunk) = body.next().await {
        bytes.extend_from_slice(&chunk.expect("stream chunk"));
    }
    bytes
}

#[test]
fn test_is_soundcloud_url() {
    assert!(soundcloud_rs::is_soundcloud_url(
        "https://soundcloud.com/artist/track"
    ));
    assert!(soundcloud_rs::is_soundcloud_url(
        "https://on.soundcloud.com/xyz123"
    ));
    assert!(soundcloud_rs::is_soundcloud_url(
        "https://m.soundcloud.com/artist/track"
    ));
    assert!(!soundcloud_rs::is_soundcloud_url(
        "https://youtube.com/watch?v=123"
    ));
}

#[test]
fn test_artwork_resize() {
    let url = "https://i1.sndcdn.com/artworks-000123-large.jpg";
    assert_eq!(
        soundcloud_rs::resize_artwork_url(url, "t500x500"),
        "https://i1.sndcdn.com/artworks-000123-t500x500.jpg"
    );
    assert_eq!(
        soundcloud_rs::resize_artwork_url(url, "-t200x200"),
        "https://i1.sndcdn.com/artworks-000123-t200x200.jpg"
    );
    assert_eq!(
        soundcloud_rs::resize_artwork_url("https://i1.sndcdn.com/other.jpg", "t500x500"),
        "https://i1.sndcdn.com/other.jpg"
    );
}

#[test]
fn formats_identifier_ids_and_urns() {
    assert_eq!(Identifier::Id(42).to_string(), "42");
    assert_eq!(Identifier::from(42_i32).to_string(), "42");
    let urn = Identifier::from("soundcloud:tracks:7");
    assert_eq!(urn.to_string(), "soundcloud:tracks:7");
    assert_eq!(Identifier::from(&urn).to_string(), "soundcloud:tracks:7");
}

#[tokio::test]
async fn client_with_client_id_skips_discovery() {
    let client = offline_client().await;
    assert_eq!(client.get_client_id_value().await, "test-client-id");
}

#[tokio::test]
async fn get_json_uses_base_url_query_and_client_id() {
    let (base_url, server) = mock_server(|request| {
        Box::pin(async move {
            let (path, query) = request.path.split_once('?').expect("query string");
            assert_eq!(path, "/tracks/1");
            assert!(query.contains("limit=5"), "query: {query}");
            assert!(query.contains("client_id=test-client-id"), "query: {query}");
            MockReply::json(200, r#"{"id":42,"title":"Mock Track"}"#)
        })
    })
    .await;
    let client = offline_client().await;
    let query = [("limit", "5")];
    let (track, status): (Track, u16) = client
        .get_json(&base_url, Some("tracks/1"), Some(&query))
        .await
        .expect("mock get_json");
    assert_eq!(status, 200);
    assert_eq!(track.id, Some(42));
    assert_eq!(track.title.as_deref(), Some("Mock Track"));
    server.abort();
}

#[tokio::test]
async fn get_json_reports_http_status_errors() {
    let (base_url, server) =
        mock_server(|_| Box::pin(async { MockReply::text(404, "missing resource") })).await;
    let client = offline_client().await;
    let err = client
        .get_json::<serde_json::Value, ()>(&base_url, Some("tracks/404"), None)
        .await
        .expect_err("404 should fail");
    match err {
        Error::HttpStatus { status, message } => {
            assert_eq!(status, 404);
            assert_eq!(message, "missing resource");
        }
        other => panic!("unexpected error: {other:?}"),
    }
    server.abort();
}

#[tokio::test]
async fn stream_source_proxies_progressive_body_and_ranges() {
    let (base_url, server) = mock_server(|request| {
        Box::pin(async move {
            match request.header("range") {
                Some("bytes=2-5") => MockReply::bytes(206, "audio/mpeg", b"cdef".to_vec())
                    .with_header("content-range", "bytes 2-5/8")
                    .with_header("accept-ranges", "bytes"),
                Some(_) => MockReply::text(416, "range not satisfiable"),
                None => MockReply::bytes(200, "audio/mpeg", b"abcdefgh".to_vec())
                    .with_header("accept-ranges", "bytes"),
            }
        })
    })
    .await;
    let client = offline_client().await;
    let source = StreamSource {
        url: format!("{base_url}/audio"),
        stream_type: StreamType::Progressive,
        proxy_url: None,
    };

    let full = client
        .stream_source(&source, None)
        .await
        .expect("full stream");
    assert_eq!(full.status, StatusCode::OK);
    assert_eq!(header(&full.headers, "accept-ranges"), Some("bytes"));
    assert_eq!(collect_body(full.body).await.as_slice(), b"abcdefgh");

    let ranged = client
        .stream_source(&source, Some("bytes=2-5"))
        .await
        .expect("ranged stream");
    assert_eq!(ranged.status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        header(&ranged.headers, "content-range"),
        Some("bytes 2-5/8")
    );
    assert_eq!(collect_body(ranged.body).await.as_slice(), b"cdef");

    let unsatisfiable = client
        .stream_source(&source, Some("bytes=100-"))
        .await
        .expect("416 is proxied");
    assert_eq!(unsatisfiable.status, StatusCode::RANGE_NOT_SATISFIABLE);
    server.abort();
}

#[tokio::test]
async fn stream_source_rejects_non_playable_types() {
    let client = offline_client().await;
    let encrypted = StreamSource {
        url: "http://127.0.0.1:1/encrypted".to_string(),
        stream_type: StreamType::Encrypted,
        proxy_url: None,
    };
    assert!(matches!(
        client.stream_source(&encrypted, None).await,
        Err(Error::DrmProtected)
    ));
    let empty = StreamSource {
        url: "http://127.0.0.1:1/empty".to_string(),
        stream_type: StreamType::None,
        proxy_url: None,
    };
    assert!(matches!(
        client.stream_source(&empty, None).await,
        Err(Error::NoPlayableStream)
    ));
}
