use std::time::Duration;

pub const SOUNDCLOUD_URL: &str = "https://soundcloud.com";
pub const SOUNDCLOUD_API_URL: &str = "https://api-v2.soundcloud.com";

pub const DEFAULT_USER_AGENT: &str = "Mozilla/5.0 (Windows NT 10.0; Win64; x64) AppleWebKit/537.36 (KHTML, like Gecko) Chrome/123.0.0.0 Safari/537.36";
pub const HTTP_CONNECT_TIMEOUT: Duration = Duration::from_secs(10);
pub const HTTP_READ_TIMEOUT: Duration = Duration::from_secs(30);
pub const STREAM_CACHE_TTL: Duration = Duration::from_secs(3 * 3600);
pub const STREAM_CACHE_CAP: usize = 128;
