use super::*;
use crate::models::config::RetryConfig;

#[tokio::test]
async fn caches_hls_playlists_by_url() {
    let client =
        Client::new_with_options(Some("test-client-id".into()), RetryConfig::default(), None)
            .await
            .expect("client");
    let url = "https://example.test/playlist.m3u8";
    let playlist = Arc::new(Playlist {
        segments: Vec::new(),
        total_size: Some(42),
        duration_seconds: None,
    });
    client.store_cached_playlist(url, playlist).await;
    let cached = client
        .fresh_cached_playlist(url)
        .await
        .expect("cached playlist");
    assert_eq!(cached.total_size, Some(42));
    assert!(
        client
            .fresh_cached_playlist("https://example.test/other.m3u8")
            .await
            .is_none()
    );
}

#[tokio::test]
async fn resolves_snipped_preview_when_no_full_transcoding_exists() {
    use tokio::io::{AsyncReadExt, AsyncWriteExt};

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        let (mut socket, _) = listener.accept().await.unwrap();
        let mut buf = [0u8; 1024];
        let _ = socket.read(&mut buf).await;
        let body = r#"{"url":"https://cdn.test/preview.mp3"}"#;
        let response = format!(
            "HTTP/1.1 200 OK\r\ncontent-type: application/json\r\ncontent-length: {}\r\nconnection: close\r\n\r\n{}",
            body.len(),
            body
        );
        let _ = socket.write_all(response.as_bytes()).await;
    });
    let client =
        Client::new_with_options(Some("test-client-id".into()), RetryConfig::default(), None)
            .await
            .expect("client");
    let track: Track = serde_json::from_value(serde_json::json!({
        "media": { "transcodings": [{
            "url": format!("http://{addr}/media/preview"),
            "preset": "mp3_1_0",
            "snipped": true,
            "format": { "protocol": "progressive" }
        }] }
    }))
    .expect("track");

    let (url, stream_type) = client
        .resolve_stream_from_track(&track)
        .await
        .expect("preview stream");
    assert_eq!(url, "https://cdn.test/preview.mp3");
    assert_eq!(stream_type, StreamType::Progressive);
}
