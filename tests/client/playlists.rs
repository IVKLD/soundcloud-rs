use soundcloud_rs::Identifier;

use crate::support::{assert_paginated, get_client, get_test_playlist_id, paging};

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_playlist() {
    let client = get_client().await;
    let identifier = Identifier::Id(get_test_playlist_id(&client).await);
    let playlist = client
        .get_playlist(&identifier)
        .await
        .expect("get_playlist should succeed");
    assert!(playlist.id.is_some(), "Playlist should have an ID");
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_playlist_reposters() {
    let client = get_client().await;
    let identifier = Identifier::Id(get_test_playlist_id(&client).await);
    let paging = paging();
    assert_paginated!(client, get_playlist_reposters, &identifier, paging);
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_playlist_tracks() {
    let client = get_client().await;
    let identifier = Identifier::Id(get_test_playlist_id(&client).await);
    let tracks = client
        .get_playlist_tracks(&identifier)
        .await
        .expect("get_playlist_tracks should succeed");
    assert!(
        tracks.iter().all(|track| track.id.is_some()),
        "Resolved playlist tracks should have IDs"
    );
}
