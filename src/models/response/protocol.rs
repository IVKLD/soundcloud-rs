pub const PROTOCOL_HLS: &str = "hls";
pub const PROTOCOL_PROGRESSIVE: &str = "progressive";
pub const PROTOCOL_ENCRYPTED: &str = "encrypted";
pub const PRESET_ABR_SQ: &str = "abr_sq";

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TranscodingKind {
    Hls,
    Progressive,
    Drm,
    Unsupported(String),
}

impl TranscodingKind {
    pub fn parse(protocol: Option<&str>) -> Self {
        let Some(protocol) = protocol
            .map(str::trim)
            .filter(|protocol| !protocol.is_empty())
        else {
            return Self::Unsupported(String::new());
        };

        let normalized = protocol.to_ascii_lowercase();
        if normalized == PROTOCOL_HLS {
            Self::Hls
        } else if normalized == PROTOCOL_PROGRESSIVE {
            Self::Progressive
        } else if normalized.contains(PROTOCOL_ENCRYPTED) {
            // Covers `cbc-encrypted-hls`, `ctr-encrypted-hls`, and future
            // encrypted SoundCloud protocol variants.
            Self::Drm
        } else {
            Self::Unsupported(protocol.to_string())
        }
    }
}
