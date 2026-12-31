use soundcloud_rs::query::{
    AlbumQuery, PlaylistsQuery, SearchAllQuery, SearchResultsQuery, TracksQuery, UsersQuery,
};

use crate::support::get_client;

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_search_tracks() {
    let client = get_client().await;
    let query = TracksQuery {
        q: Some("music".to_string()),
        limit: Some(10),
        ..Default::default()
    };
    let tracks = client
        .search_tracks(Some(&query))
        .await
        .expect("search_tracks should succeed");
    assert!(
        !tracks.collection.is_empty(),
        "Should return at least one track"
    );
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_search_users() {
    let client = get_client().await;
    let query = UsersQuery {
        q: Some("music".to_string()),
        limit: Some(10),
        ..Default::default()
    };
    let users = client
        .search_users(Some(&query))
        .await
        .expect("search_users should succeed");
    assert!(
        !users.collection.is_empty(),
        "Should return at least one user"
    );
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_search_playlists() {
    let client = get_client().await;
    let query = PlaylistsQuery {
        q: Some("music".to_string()),
        limit: Some(10),
        ..Default::default()
    };
    let playlists = client
        .search_playlists(Some(&query))
        .await
        .expect("search_playlists should succeed");
    assert!(
        !playlists.collection.is_empty(),
        "Should return at least one playlist"
    );
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_search_albums() {
    let client = get_client().await;
    let query = AlbumQuery {
        q: Some("music".to_string()),
        limit: Some(10),
        ..Default::default()
    };
    let albums = client
        .search_albums(Some(&query))
        .await
        .expect("search_albums should succeed");
    assert!(
        !albums.collection.is_empty(),
        "Should return at least one album"
    );
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_search_results() {
    let client = get_client().await;
    let query = SearchResultsQuery {
        q: Some("music".to_string()),
        limit: Some(10),
        ..Default::default()
    };
    client
        .get_search_results(Some(&query))
        .await
        .expect("get_search_results should succeed");
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_search_all() {
    let client = get_client().await;
    let query = SearchAllQuery {
        q: Some("music".to_string()),
        limit: Some(10),
        ..Default::default()
    };
    let search_results = client
        .search_all(Some(&query))
        .await
        .expect("search_all should succeed");
    assert!(
        !search_results.collection.is_empty(),
        "Should return at least one result"
    );
}
