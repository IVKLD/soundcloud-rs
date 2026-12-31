mod fetch;
mod fmp4;
mod fmp4_box;
mod fmp4_mehd;
mod playlist;
mod stream;
#[cfg(test)]
mod tests;

use std::{
    sync::Arc,
    time::{Duration, Instant},
};

pub(crate) use fetch::fetch_playlist;
pub(crate) use playlist::Playlist;
#[cfg(test)]
pub(crate) use playlist::{ByteRange, Segment};
pub(crate) use stream::stream_playlist;

const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/123.0.0.0 Safari/537.36";
const PROBE_CONCURRENCY: usize = 32;
const PREFETCH_CONCURRENCY: usize = 4;

pub(crate) const PLAYLIST_TTL: Duration = Duration::from_secs(3 * 3600);
pub(crate) const PLAYLIST_CACHE_CAP: usize = 128;

#[derive(Clone, Debug)]
pub(crate) struct CachedPlaylist {
    pub playlist: Arc<Playlist>,
    pub fetched_at: Instant,
}
