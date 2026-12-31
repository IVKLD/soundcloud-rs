use std::sync::Arc;

use bytes::Bytes;
use reqwest::{
    StatusCode,
    header::{CONTENT_LENGTH, CONTENT_RANGE},
};

use super::{
    super::fmp4::{fmp4_init_end, patch_fmp4_duration},
    support::{
        MockReply, box_offset, collect_response, init_segment, mock_server, read_u32, read_u64,
        spawn_chunked_server, test_client,
    },
};
use crate::hls::{Playlist, Segment, stream_playlist};

#[test]
fn patches_zero_durations_in_version_zero_init_box() {
    let original = init_segment(0, [0; 4]);
    let end = fmp4_init_end(&original).expect("init end");
    assert_eq!(end, original.len());
    assert_eq!(fmp4_init_end(&original[..end - 1]), None);

    let patched = patch_fmp4_duration(Bytes::from(original.clone()), 10.25);
    assert_eq!(patched.len(), original.len());
    let bytes = patched.as_ref();
    assert_eq!(read_u32(bytes, box_offset(bytes, b"mvhd") + 24), 10_250);
    assert_eq!(read_u32(bytes, box_offset(bytes, b"tkhd") + 28), 10_250);
    assert_eq!(read_u32(bytes, box_offset(bytes, b"mdhd") + 24), 452_025);
    assert_eq!(read_u32(bytes, box_offset(bytes, b"mehd") + 12), 10_250);
}

#[test]
fn patches_version_one_boxes_and_keeps_nonzero_durations() {
    let original = init_segment(1, [0; 4]);
    let patched = patch_fmp4_duration(Bytes::from(original), 5.5);
    let bytes = patched.as_ref();
    assert_eq!(read_u64(bytes, box_offset(bytes, b"mvhd") + 32), 5_500);
    assert_eq!(read_u64(bytes, box_offset(bytes, b"tkhd") + 36), 5_500);
    assert_eq!(read_u64(bytes, box_offset(bytes, b"mdhd") + 32), 242_550);
    assert_eq!(read_u64(bytes, box_offset(bytes, b"mehd") + 12), 5_500);

    let existing = init_segment(0, [1234, 5678, 9012, 3456]);
    let patched = patch_fmp4_duration(Bytes::from(existing.clone()), 10.0);
    assert_eq!(patched.as_ref(), existing.as_slice());

    let invalid = Bytes::from_static(b"not an mp4 file");
    assert_eq!(patch_fmp4_duration(invalid.clone(), 10.0), invalid);
}

#[tokio::test]
async fn stream_patches_init_segment_and_keeps_range_offsets() {
    let init = init_segment(0, [0; 4]);
    let init_len = init.len();
    let media = vec![0xA5u8; 256];
    let media_len = media.len();
    let (addr, server) = {
        let init = init.clone();
        let media = media.clone();
        mock_server(move |request| {
            let init = init.clone();
            let media = media.clone();
            Box::pin(async move {
                match request.path.as_str() {
                    "/init.mp4" => MockReply::new(200, init.clone()),
                    "/seg.m4s" => MockReply::new(200, media.clone()),
                    _ => MockReply::new(404, Vec::new()),
                }
            })
        })
        .await
    };
    let base = format!("http://{addr}/playlist.m3u8");
    let manifest =
        "#EXTM3U\n#EXT-X-MAP:URI=\"init.mp4\"\n#EXTINF:10.25,\nseg.m4s\n#EXT-X-ENDLIST\n";
    let mut playlist = Playlist::parse(manifest, &base).expect("playlist");
    assert_eq!(playlist.duration_seconds, Some(10.25));
    let total = (init_len + media_len) as u64;
    playlist.segments[0].byte_range = Some((0, init_len as u64 - 1));
    playlist.segments[1].byte_range = Some((init_len as u64, total - 1));
    playlist.total_size = Some(total);
    let playlist = Arc::new(playlist);

    let response = stream_playlist(&test_client(), playlist.clone(), None)
        .await
        .unwrap();
    let (status, headers, body) = collect_response(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(
        headers.get(CONTENT_LENGTH).unwrap().to_str().unwrap(),
        total.to_string()
    );
    assert_eq!(body.len() as u64, total);
    assert_eq!(read_u32(&body, box_offset(&body, b"mvhd") + 24), 10_250);
    assert_eq!(read_u32(&body, box_offset(&body, b"mdhd") + 24), 452_025);
    assert_eq!(&body[init_len..], media.as_slice());

    let response = stream_playlist(&test_client(), playlist, Some("bytes=100-199"))
        .await
        .unwrap();
    let (status, headers, partial) = collect_response(response).await;
    assert_eq!(status, StatusCode::PARTIAL_CONTENT);
    assert_eq!(
        headers.get(CONTENT_LENGTH).unwrap().to_str().unwrap(),
        "100"
    );
    assert_eq!(
        headers.get(CONTENT_RANGE).unwrap().to_str().unwrap(),
        format!("bytes 100-199/{total}")
    );
    assert_eq!(partial, body[100..=199]);
    server.abort();
}

#[tokio::test]
async fn stream_patches_chunked_init_before_media() {
    let init = init_segment(0, [0; 4]);
    let init_len = init.len();
    let mut payload = init;
    payload.extend_from_slice(&[0x5Au8; 64]);
    let (addr, server) = spawn_chunked_server(payload, 7, Some("audio/mp4")).await;
    let playlist = Arc::new(Playlist {
        segments: vec![Segment {
            url: format!("http://{addr}/track.m4s"),
            byte_range: None,
            upstream_range: None,
        }],
        total_size: None,
        duration_seconds: Some(10.25),
    });

    let response = stream_playlist(&test_client(), playlist, None)
        .await
        .unwrap();
    let (status, _, body) = collect_response(response).await;
    assert_eq!(status, StatusCode::OK);
    assert_eq!(body.len(), init_len + 64);
    assert_eq!(read_u32(&body, box_offset(&body, b"mvhd") + 24), 10_250);
    assert_eq!(&body[init_len..], &[0x5Au8; 64]);
    server.abort();
}
