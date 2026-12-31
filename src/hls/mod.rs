mod fetch;
mod fmp4;
mod fmp4_box;
mod fmp4_mehd;
mod playlist;
mod stream;
#[cfg(test)]
mod tests;

use std::{sync::Arc, time::Instant};

pub(crate) use fetch::fetch_playlist;
pub use playlist::ByteRange;
pub(crate) use playlist::Playlist;
#[cfg(test)]
pub(crate) use playlist::Segment;
pub(crate) use stream::stream_playlist;

pub(crate) use crate::constants::{
    DEFAULT_USER_AGENT, STREAM_CACHE_CAP as PLAYLIST_CACHE_CAP, STREAM_CACHE_TTL as PLAYLIST_TTL,
};

const PROBE_CONCURRENCY: usize = 32;
const PREFETCH_CONCURRENCY: usize = 4;

#[derive(Clone, Debug)]
pub(crate) struct CachedPlaylist {
    pub playlist: Arc<Playlist>,
    pub fetched_at: Instant,
}
