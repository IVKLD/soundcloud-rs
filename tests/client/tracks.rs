use soundcloud_rs::{
    Identifier,
    response::{StreamType, Waveform},
};

use crate::support::{assert_paginated, get_client, get_test_track_id, paging};

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_track() {
    let client = get_client().await;
    let track_id = get_test_track_id(&client).await;
    let track = client
        .get_track(&Identifier::Id(track_id))
        .await
        .expect("get_track should succeed");
    assert!(track.id.is_some(), "Track should have an ID");
    let urn = track.urn.clone().expect("Track should have a URN");
    let by_urn = client
        .get_track(&Identifier::Urn(urn))
        .await
        .expect("get_track with URN should succeed");
    assert_eq!(by_urn.id, track.id);
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_track_related() {
    let client = get_client().await;
    let identifier = Identifier::Id(get_test_track_id(&client).await);
    let paging = paging();
    assert_paginated!(client, get_track_related, &identifier, paging);
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_resolve_stream() {
    let client = get_client().await;
    let track_id = get_test_track_id(&client).await;
    let (url, stream_type) = client
        .resolve_stream(track_id)
        .await
        .expect("resolve_stream should succeed");
    assert!(!url.is_empty(), "Stream URL should not be empty");
    assert!(
        url.starts_with("http"),
        "Stream URL should be a valid HTTP URL"
    );
    assert!(matches!(
        stream_type,
        StreamType::Hls | StreamType::Progressive
    ));
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_track_waveform() {
    let client = get_client().await;
    let identifier = Identifier::Id(get_test_track_id(&client).await);
    let waveform: Waveform = client
        .get_track_waveform(&identifier)
        .await
        .expect("get_track_waveform should succeed");
    assert!(
        waveform.samples.is_some() || waveform.width.is_some(),
        "Waveform should have some data"
    );
}
