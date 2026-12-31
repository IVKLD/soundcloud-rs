use soundcloud_rs::{
    Client, Identifier,
    query::{Paging, PlaylistsQuery, TracksQuery},
};

pub async fn get_client() -> Client {
    Client::new().await.expect("Failed to create client")
}

pub async fn get_test_track_id(client: &Client) -> i64 {
    let query = TracksQuery {
        q: Some("music".to_string()),
        limit: Some(1),
        ..Default::default()
    };
    let tracks = client
        .search_tracks(Some(&query))
        .await
        .expect("Failed to search tracks");
    tracks
        .collection
        .first()
        .expect("No tracks found in search")
        .id
        .expect("Track has no ID")
}

pub async fn get_test_user_id(client: &Client) -> i64 {
    let track_id = get_test_track_id(client).await;
    let track = client
        .get_track(&Identifier::Id(track_id))
        .await
        .expect("Failed to get track");
    track
        .user
        .and_then(|user| user.id)
        .expect("Track has no user ID")
}

pub async fn get_test_playlist_id(client: &Client) -> i64 {
    let query = PlaylistsQuery {
        q: Some("music".to_string()),
        limit: Some(1),
        ..Default::default()
    };
    let playlists = client
        .search_playlists(Some(&query))
        .await
        .expect("Failed to search playlists");
    playlists
        .collection
        .first()
        .expect("No playlists found in search")
        .id
        .expect("Playlist has no ID")
}

pub fn paging() -> Paging {
    Paging {
        limit: Some(5),
        offset: Some(0),
        ..Default::default()
    }
}

macro_rules! assert_paginated {
    ($client:expr, $method:ident, $identifier:expr, $paging:expr) => {{
        $client.$method($identifier, None).await.expect(concat!(
            stringify!($method),
            " without pagination should succeed"
        ));
        $client
            .$method($identifier, Some(&$paging))
            .await
            .expect(concat!(
                stringify!($method),
                " with pagination should succeed"
            ));
    }};
}

pub(crate) use assert_paginated;
