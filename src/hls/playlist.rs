use url::Url;

use super::fmp4::parse_extinf_seconds;
use crate::models::error::Error;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Segment {
    pub url: String,
    pub byte_range: Option<(u64, u64)>,
    pub upstream_range: Option<(u64, u64)>,
}

#[derive(Clone, Debug)]
pub(crate) struct Playlist {
    pub segments: Vec<Segment>,
    pub total_size: Option<u64>,
    pub duration_seconds: Option<f64>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum ByteRange {
    Full,
    Partial(u64, u64),
    Unsatisfiable,
}

impl ByteRange {
    pub(crate) fn parse(header: Option<&str>, total: u64) -> Self {
        let Some(spec) = header.and_then(|h| h.trim().strip_prefix("bytes=")) else {
            return Self::Full;
        };
        let Some((start, end)) = spec.split_once('-').filter(|_| !spec.contains(',')) else {
            return Self::Full;
        };
        if total == 0 {
            return Self::Unsatisfiable;
        }
        let last = total - 1;
        if start.is_empty() {
            return match end.parse::<u64>() {
                Ok(n) if n > 0 => Self::Partial(total.saturating_sub(n), last),
                _ => Self::Unsatisfiable,
            };
        }
        let Ok(start) = start.parse::<u64>() else {
            return Self::Unsatisfiable;
        };
        if start >= total {
            return Self::Unsatisfiable;
        }
        match end.parse::<u64>() {
            Ok(e) if e >= start => Self::Partial(start, e.min(last)),
            Err(_) if end.is_empty() => Self::Partial(start, last),
            _ => Self::Unsatisfiable,
        }
    }
}

impl Playlist {
    pub(crate) fn is_hls_url(url: &str) -> bool {
        Url::parse(url)
            .map(|u| u.path().to_ascii_lowercase().ends_with(".m3u8"))
            .unwrap_or_else(|_| url.to_ascii_lowercase().contains(".m3u8"))
    }

    pub(crate) fn parse(manifest_text: &str, base_url: &str) -> Result<Self, Error> {
        let mut urls = Vec::new();
        let mut duration_sum = 0.0f64;
        for line in manifest_text
            .lines()
            .map(str::trim)
            .filter(|l| !l.is_empty())
        {
            let Some(rest) = line.strip_prefix('#') else {
                urls.push(resolve_url(base_url, line));
                continue;
            };
            let (tag, value) = rest
                .split_once(':')
                .map_or((rest, None), |(t, v)| (t, Some(v)));
            let tag = tag.trim().to_ascii_uppercase();
            if tag.is_empty() {
                continue;
            }
            match (tag.as_str(), value) {
                ("EXT-X-KEY" | "EXT-X-SESSION-KEY", attrs) => validate_key(attrs.unwrap_or(""))?,
                ("EXT-X-MAP", Some(v)) => {
                    urls.extend(attr_value(v, "URI").map(|u| resolve_url(base_url, &u)));
                }
                ("EXTINF", Some(v)) => {
                    if let Some(seconds) = parse_extinf_seconds(v) {
                        duration_sum += seconds;
                    }
                }
                _ => {}
            }
        }
        if urls.is_empty() {
            return Err(Error::EmptyHlsPlaylist);
        }
        let pairs: Option<Vec<(u64, u64)>> =
            urls.iter().map(|u| extract_media_numbers(u)).collect();
        let (segments, total_size) = match pairs {
            Some(pairs) => normalize_ranges(&urls, &pairs),
            None => unranged(&urls),
        };
        Ok(Self {
            segments,
            total_size,
            duration_seconds: (duration_sum > 0.0).then_some(duration_sum),
        })
    }

    pub(crate) fn single_nested_playlist_url(&self) -> Option<&str> {
        (self.segments.len() == 1 && Self::is_hls_url(&self.segments[0].url))
            .then(|| self.segments[0].url.as_str())
    }
}

fn resolve_url(base_url: &str, target: &str) -> String {
    Url::parse(target)
        .or_else(|_| Url::parse(base_url).and_then(|b| b.join(target)))
        .map_or_else(|_| target.to_string(), |u| u.to_string())
}

fn extract_media_numbers(url: &str) -> Option<(u64, u64)> {
    let path = Url::parse(url).ok()?.path().to_string();
    let parts: Vec<_> = path.split('/').filter(|s| !s.is_empty()).collect();
    parts
        .windows(3)
        .find_map(|w| match (w[0], w[1].parse(), w[2].parse()) {
            ("media", Ok(s), Ok(e)) if e >= s => Some((s, e)),
            _ => None,
        })
}

fn segment(url: String, range: Option<(u64, u64)>) -> Segment {
    Segment {
        url,
        byte_range: range,
        upstream_range: range,
    }
}

fn normalize_ranges(urls: &[String], pairs: &[(u64, u64)]) -> (Vec<Segment>, Option<u64>) {
    let (mut inclusive, mut exclusive) = (true, true);
    for w in pairs.windows(2) {
        inclusive &= w[0].1 >= w[0].0 && w[1].0 == w[0].1 + 1;
        exclusive &= w[0].1 > w[0].0 && w[1].0 == w[0].1;
    }
    if pairs.is_empty() || pairs[0].0 != 0 || !(inclusive || exclusive) {
        return unranged(urls);
    }
    let segments = urls
        .iter()
        .cloned()
        .zip(pairs.iter().copied())
        .map(|(url, (s, e))| segment(url, Some((s, e - !inclusive as u64))))
        .collect();
    let total = pairs
        .last()
        .map(|&(_, e)| if inclusive { e + 1 } else { e });
    (segments, total)
}

fn unranged(urls: &[String]) -> (Vec<Segment>, Option<u64>) {
    (
        urls.iter().cloned().map(|u| segment(u, None)).collect(),
        None,
    )
}

fn validate_key(input: &str) -> Result<(), Error> {
    let (mut method, mut keyformat, mut uri) = (None::<String>, None::<String>, None::<String>);
    for (name, value) in attr_pairs(input) {
        let value = value.trim();
        match name.to_ascii_uppercase().as_str() {
            "METHOD" if !value.is_empty() => method = Some(value.to_ascii_uppercase()),
            "KEYFORMAT" => keyformat = Some(value.to_string()),
            "URI" => uri = Some(value.to_string()),
            _ => {}
        }
    }
    let drm = method
        .as_deref()
        .is_some_and(|m| m.starts_with("SAMPLE-AES"))
        || keyformat
            .as_deref()
            .is_some_and(|k| !k.eq_ignore_ascii_case("identity"))
        || uri
            .as_deref()
            .is_some_and(|u| u.to_ascii_lowercase().starts_with("skd://"));
    if drm {
        return Err(Error::DrmProtected);
    }
    if method.as_deref() == Some("NONE") {
        return Ok(());
    }
    Err(Error::UnsupportedHlsEncryption(
        method.unwrap_or_else(|| "<missing>".to_string()),
    ))
}

fn attr_value(input: &str, attribute: &str) -> Option<String> {
    attr_pairs(input)
        .into_iter()
        .find(|(n, _)| n.eq_ignore_ascii_case(attribute))
        .map(|(_, v)| v)
}

/// Parses an HLS attribute list, respecting quoted commas and spaces.
fn trim_attr_list(input: &str) -> &str {
    input.trim_start_matches(|c: char| c == ',' || c.is_whitespace())
}

fn attr_pairs(input: &str) -> Vec<(String, String)> {
    let (mut out, mut rest) = (Vec::new(), trim_attr_list(input));
    while !rest.is_empty() {
        let Some(eq) = rest.find('=') else {
            break;
        };
        if let Some(comma) = rest.find(',')
            && comma < eq
        {
            rest = trim_attr_list(&rest[comma + 1..]);
            continue;
        }
        let name = rest[..eq].trim();
        let after = rest[eq + 1..].trim_start();
        let (value, next) = if let Some(q) = after.strip_prefix('"') {
            let (value, tail) = q.split_once('"').unwrap_or((q, ""));
            (value, tail.split_once(',').map_or("", |(_, n)| n))
        } else {
            after
                .split_once(',')
                .map_or((after.trim(), ""), |(v, n)| (v.trim(), n))
        };
        if !name.is_empty() {
            out.push((name.to_string(), value.to_string()));
        }
        rest = trim_attr_list(next);
    }
    out
}
