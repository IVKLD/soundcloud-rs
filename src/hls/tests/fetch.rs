use super::support::{MockReply, mock_server, test_client};
use crate::hls::fetch::{parse_content_range_total, probe_segment_size};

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
    let (addr, server) = mock_server(|request| {
        Box::pin(async move {
            if request.path.starts_with("/segment.m4s") {
                return MockReply::new(206, b"x".to_vec())
                    .with_header("Content-Range", "bytes 0-0/122771");
            }
            if request.path.starts_with("/init.mp4") {
                return MockReply::new(200, Vec::new()).with_header("Content-Length", "761");
            }
            MockReply::new(404, Vec::new())
        })
    })
    .await;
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
    server.abort();
}
