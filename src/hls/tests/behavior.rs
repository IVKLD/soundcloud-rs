use std::{
    sync::{
        Arc, Mutex,
        atomic::{AtomicUsize, Ordering},
    },
    time::Duration,
};

use futures::StreamExt;
use reqwest::{
    StatusCode,
    header::{ACCEPT_RANGES, CONTENT_LENGTH, CONTENT_RANGE, HeaderValue},
};

use super::{
    collect_response, mock_server, ranged_playlist, request_path, requested_segments,
    segment_index, test_client,
};
use crate::{hls::stream_playlist, models::error::Error};

#[tokio::test]
async fn prefetches_segments_concurrently_and_preserves_order() {
    let payloads: Vec<Vec<u8>> = (0..8u8)
        .map(|index| vec![b'A' + index; 8 + usize::from(index) * 3])
        .collect();
    let expected: Vec<u8> = payloads.iter().flatten().copied().collect();
    let active = Arc::new(AtomicUsize::new(0));
    let peak = Arc::new(AtomicUsize::new(0));
    let (addr, server) = {
        let payloads = payloads.clone();
        let active = active.clone();
        let peak = peak.clone();
        mock_server(move |request| {
            let payloads = payloads.clone();
            let active = active.clone();
            let peak = peak.clone();
            Box::pin(async move {
                let path = request_path(&request);
                let index = segment_index(&path).expect("segment index");
                let now = active.fetch_add(1, Ordering::SeqCst) + 1;
                peak.fetch_max(now, Ordering::SeqCst);
                // Later segments finish faster than earlier ones to reorder completions.
                let delay = if index.is_multiple_of(2) { 80 } else { 20 };
                tokio::time::sleep(Duration::from_millis(delay)).await;
                active.fetch_sub(1, Ordering::SeqCst);
                (200, payloads[index].clone())
            })
        })
        .await
    };
    let playlist = Arc::new(ranged_playlist(addr, &payloads));
    let response = stream_playlist(&test_client(), playlist, None)
        .await
        .unwrap();
    let (status, headers, body) = collect_response(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get(CONTENT_LENGTH).unwrap(),
        &HeaderValue::from_str(&expected.len().to_string()).unwrap()
    );
    assert_eq!(body, expected);
    assert!(peak.load(Ordering::SeqCst) > 1);
    server.abort();
}

#[tokio::test]
async fn range_requests_slice_segments_and_skip_unneeded_segments() {
    let payloads = vec![
        b"0123456789".to_vec(),
        b"abcdefghij".to_vec(),
        b"KLMNOPQRST".to_vec(),
        b"uvwxyz!@#$".to_vec(),
    ];
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let (addr, server) = {
        let payloads = payloads.clone();
        let requests = requests.clone();
        mock_server(move |request| {
            let path = request_path(&request);
            let payloads = payloads.clone();
            let requests = requests.clone();
            Box::pin(async move {
                requests.lock().unwrap().push(path.clone());
                let index = segment_index(&path).expect("segment index");
                (200, payloads[index].clone())
            })
        })
        .await
    };
    let playlist = Arc::new(ranged_playlist(addr, &payloads));
    let cases: [(&'static str, &'static str, &'static [u8], &[usize]); 5] = [
        ("bytes=3-18", "bytes 3-18/40", b"3456789abcdefghi", &[0, 1]),
        ("bytes=12-15", "bytes 12-15/40", b"cdef", &[1]),
        ("bytes=35-", "bytes 35-39/40", b"z!@#$", &[3]),
        ("bytes=25-27", "bytes 25-27/40", b"PQR", &[2]),
        ("bytes=-4", "bytes 36-39/40", b"!@#$", &[3]),
    ];
    for (range, expected_range, expected_body, expected_segments) in cases {
        requests.lock().unwrap().clear();
        let response = stream_playlist(&test_client(), playlist.clone(), Some(range))
            .await
            .unwrap();
        let (status, headers, body) = collect_response(response).await;
        assert_eq!(status, StatusCode::PARTIAL_CONTENT, "range {range}");
        assert_eq!(
            headers.get(CONTENT_RANGE).unwrap().to_str().unwrap(),
            expected_range,
            "range {range}"
        );
        assert_eq!(
            headers.get(CONTENT_LENGTH).unwrap().to_str().unwrap(),
            expected_body.len().to_string(),
            "range {range}"
        );
        assert_eq!(
            headers.get(ACCEPT_RANGES).unwrap().to_str().unwrap(),
            "bytes"
        );
        assert_eq!(body, expected_body, "range {range}");
        assert_eq!(
            requested_segments(&requests),
            expected_segments,
            "range {range}"
        );
    }
    server.abort();
}

#[tokio::test]
async fn unsatisfiable_range_returns_416_without_fetching_segments() {
    let requests = Arc::new(Mutex::new(Vec::<String>::new()));
    let (addr, server) = {
        let requests = requests.clone();
        mock_server(move |request| {
            let path = request_path(&request);
            let requests = requests.clone();
            Box::pin(async move {
                requests.lock().unwrap().push(path);
                (200, b"unexpected".to_vec())
            })
        })
        .await
    };
    let playlist = Arc::new(ranged_playlist(addr, &[b"0123456789".to_vec()]));
    let response = stream_playlist(&test_client(), playlist, Some("bytes=100-200"))
        .await
        .unwrap();
    let (status, headers, body) = collect_response(response).await;
    assert_eq!(status, StatusCode::RANGE_NOT_SATISFIABLE);
    assert_eq!(
        headers.get(CONTENT_RANGE).unwrap().to_str().unwrap(),
        "bytes */10"
    );
    assert!(body.is_empty());
    assert!(requests.lock().unwrap().is_empty());
    server.abort();
}

#[tokio::test]
async fn first_segment_auth_error_maps_to_hls_stream_expired() {
    for http_status in [401u16, 403u16] {
        let (addr, server) =
            mock_server(move |_| Box::pin(async move { (http_status, Vec::new()) })).await;
        let playlist = Arc::new(ranged_playlist(addr, &[vec![1u8; 10], vec![2u8; 10]]));
        match stream_playlist(&test_client(), playlist, None).await {
            Err(Error::HlsStreamExpired) => {}
            Ok(_) => panic!("expected Error::HlsStreamExpired for HTTP {http_status}"),
            Err(other) => panic!("unexpected error for HTTP {http_status}: {other}"),
        }
        server.abort();
    }
}

#[tokio::test]
async fn mid_stream_segment_error_is_returned_in_body_stream() {
    let payloads = vec![b"first".to_vec(), b"second".to_vec(), b"third".to_vec()];
    let (addr, server) = {
        let payloads = payloads.clone();
        mock_server(move |request| {
            let payloads = payloads.clone();
            Box::pin(async move {
                let path = request_path(&request);
                let index = segment_index(&path).expect("segment index");
                if index == 1 {
                    (500, Vec::new())
                } else {
                    (200, payloads[index].clone())
                }
            })
        })
        .await
    };
    let playlist = Arc::new(ranged_playlist(addr, &payloads));
    let response = stream_playlist(&test_client(), playlist, None)
        .await
        .unwrap();
    assert_eq!(response.status, StatusCode::OK);
    let mut stream = response.body;
    let mut ok_bytes = Vec::new();
    let mut errors = 0usize;
    while let Some(item) = stream.next().await {
        match item {
            Ok(chunk) => ok_bytes.extend_from_slice(&chunk),
            Err(_) => errors += 1,
        }
    }
    assert_eq!(errors, 1);
    let mut expected = payloads[0].clone();
    expected.extend_from_slice(&payloads[2]);
    assert_eq!(ok_bytes, expected);
    server.abort();
}
