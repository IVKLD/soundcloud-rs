use super::paged_query;

paged_query!(PlaylistsQuery {
    access: Option<String>,
    show_tracks: Option<bool>,
});
