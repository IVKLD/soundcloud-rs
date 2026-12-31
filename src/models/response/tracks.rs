use serde::{Deserialize, Serialize};

use crate::{
    models::response::{PagingCollection, users::UserSummary},
    utils::resize_artwork_url,
};

pub type Tracks = PagingCollection<Track>;

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct Track {
    pub access: Option<String>,
    pub artwork_url: Option<String>,
    pub bpm: Option<f64>,
    pub comment_count: Option<i64>,
    pub created_at: Option<String>,
    pub description: Option<String>,
    pub download_url: Option<String>,
    pub downloadable: Option<bool>,
    pub duration: Option<i64>,
    pub embeddable_by: Option<String>,
    pub favoritings_count: Option<i64>,
    pub genre: Option<String>,
    pub id: Option<i64>,
    pub isrc: Option<String>,
    pub kind: Option<String>,
    pub label_name: Option<String>,
    pub license: Option<String>,
    pub media: Option<Media>,
    pub permalink_url: Option<String>,
    pub playback_count: Option<i64>,
    pub policy: Option<String>,
    pub monetization_model: Option<String>,
    pub publisher_metadata: Option<PublisherMetadata>,
    pub purchase_title: Option<String>,
    pub purchase_url: Option<String>,
    pub release: Option<String>,
    pub release_day: Option<i32>,
    pub release_month: Option<i32>,
    pub release_year: Option<i32>,
    pub reposts_count: Option<i64>,
    pub sharing: Option<String>,
    pub stream_url: Option<String>,
    pub streamable: Option<bool>,
    pub tag_list: Option<String>,
    pub title: Option<String>,
    pub urn: Option<String>,
    pub user: Option<UserSummary>,
    pub user_favorite: Option<bool>,
    pub user_playback_count: Option<i64>,
    pub waveform_url: Option<String>,
}

impl Track {
    pub fn artwork_url_with_size(&self, size: &str) -> Option<String> {
        self.artwork_url
            .as_deref()
            .map(|u| resize_artwork_url(u, size))
    }
}

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct PublisherMetadata {
    pub id: Option<i64>,
    pub urn: Option<String>,
    pub contains_music: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct Media {
    pub transcodings: Option<Vec<Transcoding>>,
}

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct Transcoding {
    pub url: Option<String>,
    pub preset: Option<String>,
    pub duration: Option<i64>,
    pub snipped: Option<bool>,
    pub format: Option<TranscodingFormat>,
    pub quality: Option<String>,
    pub is_legacy_transcoding: Option<bool>,
}

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct TranscodingFormat {
    pub protocol: Option<StreamType>,
    pub mime_type: Option<String>,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum StreamType {
    Hls,
    Progressive,
    Encrypted,
    None,
}

impl Serialize for StreamType {
    fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(match self {
            Self::Hls => "hls",
            Self::Progressive => "progressive",
            Self::Encrypted => "encrypted",
            Self::None => "none",
        })
    }
}

impl<'de> Deserialize<'de> for StreamType {
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        let raw = String::deserialize(deserializer)?;
        let normalized = raw.trim().to_ascii_lowercase();
        Ok(match normalized.as_str() {
            "hls" => Self::Hls,
            "progressive" => Self::Progressive,
            other if other.contains("encrypted") => Self::Encrypted,
            _ => Self::None,
        })
    }
}

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct Stream {
    pub url: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Clone, PartialEq, Eq)]
pub struct StreamSource {
    pub url: String,
    pub stream_type: StreamType,
    pub proxy_url: Option<String>,
}

#[derive(Debug, Serialize, Deserialize, Default, Clone)]
pub struct Waveform {
    pub samples: Option<Vec<f64>>,
    pub width: Option<i32>,
    pub height: Option<i32>,
}

#[cfg(test)]
mod tests {
    use serde_json::json;

    use super::{StreamType, Track};

    #[test]
    fn parses_playback_policy_and_encrypted_protocols() {
        let payload = json!({
            "id": 1,
            "policy": "ALLOW",
            "monetization_model": "NOT_APPLICABLE",
            "media": {
                "transcodings": [
                    { "format": { "protocol": "cbc-encrypted-hls" } },
                    { "format": { "protocol": "ctr-encrypted-hls" } },
                    { "format": { "protocol": "hls" } },
                    { "format": { "protocol": "progressive" } },
                    { "format": { "protocol": "dash" } }
                ]
            }
        });

        let track: Track = serde_json::from_value(payload).expect("track");
        assert_eq!(track.policy.as_deref(), Some("ALLOW"));
        assert_eq!(track.monetization_model.as_deref(), Some("NOT_APPLICABLE"));
        let protocols: Vec<_> = track
            .media
            .and_then(|media| media.transcodings)
            .expect("transcodings")
            .into_iter()
            .map(|transcoding| transcoding.format.expect("format").protocol)
            .collect();
        assert_eq!(
            protocols,
            vec![
                Some(StreamType::Encrypted),
                Some(StreamType::Encrypted),
                Some(StreamType::Hls),
                Some(StreamType::Progressive),
                Some(StreamType::None),
            ]
        );
    }
}
