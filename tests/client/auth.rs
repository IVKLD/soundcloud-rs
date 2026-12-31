use crate::support::get_client;

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_client_new() {
    let client = get_client().await;
    let client_id = client.get_client_id_value().await;
    assert!(!client_id.is_empty(), "Client ID should not be empty");
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_refresh_client_id() {
    let client = get_client().await;
    *client.client_id.write().await = "stale-client-id".to_string();
    client
        .refresh_client_id()
        .await
        .expect("Failed to refresh client ID");
    let new_id = client.get_client_id_value().await;
    assert!(!new_id.is_empty(), "New client ID should not be empty");
    assert_ne!(
        new_id, "stale-client-id",
        "Refresh must replace the stored client ID"
    );
}

#[tokio::test]
#[ignore = "requires live SoundCloud network"]
async fn test_health_check() {
    let client = get_client().await;
    assert!(client.health_check().await, "health_check should succeed");
}
