use super::paged_query;

paged_query!(TracksQuery {
    ids: Option<String>,
    urns: Option<String>,
    genres: Option<String>,
    tags: Option<String>,
    bpm: Option<String>,
    duration: Option<String>,
    created_at: Option<String>,
    access: Option<String>,
});
