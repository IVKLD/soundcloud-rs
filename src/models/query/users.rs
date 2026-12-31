use super::paged_query;

paged_query!(UsersQuery {
    ids: Option<String>,
    urns: Option<String>,
});

#[derive(Debug, serde::Serialize, serde::Deserialize, Default, Clone)]
pub struct UserTrackLikesQuery {
    pub limit: Option<u32>,
    pub offset: Option<String>,
}
