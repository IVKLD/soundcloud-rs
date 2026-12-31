use std::sync::{Arc, Mutex};

use reqwest::StatusCode;

use super::*;

#[allow(clippy::duplicate_mod)]
#[path = "../../hls/tests/support/http.rs"]
mod support_http;

use support_http::{MockReply, collect_response, mock_server, soundcloud_client};

#[tokio::test]
async fn caches_hls_playlists_by_url() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let (addr, server) = {
        let requests = requests.clone();
        mock_server(move |request| {
            let requests = requests.clone();
            Box::pin(async move {
                requests.lock().unwrap().push(request.path.clone());
                if request.path.ends_with(".m3u8") {
                    return MockReply::new(
                        200,
                        "#EXTM3U\n#EXTINF:5,\nmedia/0/5/seg.mp3\n#EXT-X-ENDLIST\n",
                    );
                }
                MockReply::new(200, b"audio".to_vec())
            })
        })
        .await
    };
    let client = soundcloud_client().await;
    let stream_source = |name: &str| StreamSource {
        url: format!("http://{addr}/{name}.m3u8"),
        stream_type: StreamType::Hls,
        proxy_url: None,
    };
    for name in ["a", "a", "b"] {
        let response = client
            .stream_source(&stream_source(name), None)
            .await
            .expect("hls response");
        let (status, _, body) = collect_response(response).await;
        assert_eq!(status, StatusCode::OK);
        assert_eq!(body, b"audio");
    }
    let requests = requests.lock().unwrap();
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.as_str() == "/a.m3u8")
            .count(),
        1
    );
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.as_str() == "/b.m3u8")
            .count(),
        1
    );
    assert_eq!(
        requests
            .iter()
            .filter(|path| path.as_str() == "/media/0/5/seg.mp3")
            .count(),
        3
    );
    server.abort();
}

#[tokio::test]
async fn resolves_snipped_preview_when_no_full_transcoding_exists() {
    let (addr, server) = mock_server(|request| {
        Box::pin(async move {
            if request.path.starts_with("/media/preview") {
                return MockReply::new(
                    200,
                    r#"{"url":"https://cdn.test/preview.mp3"}"#.as_bytes().to_vec(),
                )
                .with_header("content-type", "application/json");
            }
            MockReply::new(404, Vec::new())
        })
    })
    .await;
    let client = soundcloud_client().await;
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
    server.abort();
}
