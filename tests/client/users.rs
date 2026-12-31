use soundcloud_rs::Identifier;

use crate::support::{assert_paginated, get_client, get_test_user_id, paging};

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_user() {
    let client = get_client().await;
    let identifier = Identifier::Id(get_test_user_id(&client).await);
    let user = client
        .get_user(&identifier)
        .await
        .expect("get_user should succeed");
    assert!(user.id.is_some(), "User should have an ID");
    let urn = user.urn.clone().expect("User should have a URN");
    let by_urn = client
        .get_user(&Identifier::Urn(urn))
        .await
        .expect("get_user with URN should succeed");
    assert_eq!(by_urn.id, user.id);
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_user_followers() {
    let client = get_client().await;
    let identifier = Identifier::Id(get_test_user_id(&client).await);
    let paging = paging();
    assert_paginated!(client, get_user_followers, &identifier, paging);
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_user_followings() {
    let client = get_client().await;
    let identifier = Identifier::Id(get_test_user_id(&client).await);
    let paging = paging();
    assert_paginated!(client, get_user_followings, &identifier, paging);
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_user_playlists() {
    let client = get_client().await;
    let identifier = Identifier::Id(get_test_user_id(&client).await);
    let paging = paging();
    assert_paginated!(client, get_user_playlists, &identifier, paging);
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_user_tracks() {
    let client = get_client().await;
    let identifier = Identifier::Id(get_test_user_id(&client).await);
    let paging = paging();
    assert_paginated!(client, get_user_tracks, &identifier, paging);
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_get_user_reposts() {
    let client = get_client().await;
    let identifier = Identifier::Id(get_test_user_id(&client).await);
    let paging = paging();
    assert_paginated!(client, get_user_reposts, &identifier, paging);
}
