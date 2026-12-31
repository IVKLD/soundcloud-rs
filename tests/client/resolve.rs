use soundcloud_rs::ResolvedResource;

use crate::support::get_client;

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_resolve_url() {
    let client = get_client().await;
    let resolved = client
        .resolve_url("https://soundcloud.com/forss/flickermood")
        .await
        .expect("resolve_url should succeed");
    let ResolvedResource::Track(track) = resolved else {
        panic!("Resolved resource should be a Track");
    };
    assert!(track.id.is_some(), "Resolved resource should have an ID");
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_resolve_short_url() {
    let client = get_client().await;
    let resolved = client
        .resolve_url("https://on.soundcloud.com/smX2jJTLh6uMOsMm8C")
        .await
        .expect("resolve_url should succeed");
    let ResolvedResource::Track(track) = resolved else {
        panic!("Resolved resource should be a Track");
    };
    assert!(track.id.is_some(), "Resolved resource should have an ID");
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_resolve_system_playlist_url() {
    let client = get_client().await;
    let resolved = client
        .resolve_url("https://soundcloud.com/discover/sets/liked-by::781685236")
        .await
        .expect("resolve_url should succeed");
    let ResolvedResource::SystemPlaylist(playlist) = resolved else {
        panic!("Resolved resource should be a SystemPlaylist");
    };
    assert!(playlist.id.is_some(), "Resolved resource should have an ID");
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_resolve_to_tracks() {
    let client = get_client().await;
    let tracks = client
        .resolve_to_tracks("https://soundcloud.com/octobersveryown/drake-back-to-back-freestyle")
        .await
        .expect("resolve_to_tracks should succeed");
    assert_eq!(tracks.len(), 1);
    assert!(tracks[0].id.is_some());
}
