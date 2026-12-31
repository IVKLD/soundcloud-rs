use super::fmp4_box::{box_size, scaled_ticks};

fn is_removable_box(kind: &[u8]) -> bool {
    kind == b"udta" || kind == b"free" || kind == b"skip"
}

fn find_child(data: &[u8], start: usize, end: usize, kind: &[u8]) -> Option<(usize, usize)> {
    let mut offset = start;
    while offset + 8 <= end {
        let size = box_size(data, offset, end)?;
        if &data[offset + 4..offset + 8] == kind {
            return Some((offset, size));
        }
        offset += size;
    }
    None
}

fn has_mehd(data: &[u8], moov_start: usize, moov_end: usize) -> bool {
    let Some((mvex_offset, mvex_size)) = find_child(data, moov_start + 8, moov_end, b"mvex") else {
        return false;
    };
    find_child(data, mvex_offset + 8, mvex_offset + mvex_size, b"mehd").is_some()
}

fn mehd_box(ticks: u64) -> Vec<u8> {
    if ticks <= u64::from(u32::MAX) {
        let mut out = Vec::with_capacity(16);
        out.extend_from_slice(&16u32.to_be_bytes());
        out.extend_from_slice(b"mehd");
        out.extend_from_slice(&[0, 0, 0, 0]);
        out.extend_from_slice(&(ticks as u32).to_be_bytes());
        return out;
    }
    let mut out = Vec::with_capacity(20);
    out.extend_from_slice(&20u32.to_be_bytes());
    out.extend_from_slice(b"mehd");
    out.extend_from_slice(&[1, 0, 0, 0]);
    out.extend_from_slice(&ticks.to_be_bytes());
    out
}

fn free_box(size: usize) -> Vec<u8> {
    let mut out = vec![0u8; size];
    out[..4].copy_from_slice(&(size as u32).to_be_bytes());
    out[4..8].copy_from_slice(b"free");
    out
}

/// Inserts a `mvex/mehd` box with the full track duration when the init
/// segment does not have one. Firefox needs `mehd` for fragmented MP4 and
/// otherwise reports a provisional duration while fragments stream in.
///
/// Reclaims space from optional `udta`/`free`/`skip` boxes so the init (and
/// therefore the whole stream length and all HTTP range offsets) stays
/// byte-for-byte the same length.
pub(crate) fn insert_mehd(
    data: &mut [u8],
    moov_start: usize,
    moov_end: usize,
    duration_seconds: f64,
    timescale: u32,
) {
    if timescale == 0 || has_mehd(data, moov_start, moov_end) {
        return;
    }
    let ticks = scaled_ticks(duration_seconds, timescale);
    if ticks == 0 {
        return;
    }
    let Some((mvex_offset, mvex_size)) = find_child(data, moov_start + 8, moov_end, b"mvex") else {
        return;
    };
    let mehd = mehd_box(ticks);
    let mehd_len = mehd.len();
    let (body_start, body_end) = (moov_start + 8, moov_end);
    let Some(reclaimable) = removable_size(data, body_start, body_end) else {
        return;
    };
    if reclaimable < mehd_len || (reclaimable > mehd_len && reclaimable - mehd_len < 8) {
        return;
    }
    let leftover = reclaimable - mehd_len;
    let mut body = Vec::with_capacity(body_end - body_start);
    let mut offset = body_start;
    while offset + 8 <= body_end {
        let Some(size) = box_size(data, offset, body_end) else {
            return;
        };
        if is_removable_box(&data[offset + 4..offset + 8]) {
            offset += size;
            continue;
        }
        if offset == mvex_offset {
            body.extend_from_slice(&((mvex_size + mehd_len) as u32).to_be_bytes());
            body.extend_from_slice(b"mvex");
            body.extend_from_slice(&mehd);
            body.extend_from_slice(&data[offset + 8..offset + size]);
        } else {
            body.extend_from_slice(&data[offset..offset + size]);
        }
        offset += size;
    }
    if body.len() + leftover != body_end - body_start {
        return;
    }
    if leftover > 0 {
        body.extend_from_slice(&free_box(leftover));
    }
    data[body_start..body_end].copy_from_slice(&body);
}

fn removable_size(data: &[u8], start: usize, end: usize) -> Option<usize> {
    let mut total = 0usize;
    let mut offset = start;
    while offset + 8 <= end {
        let size = box_size(data, offset, end)?;
        if is_removable_box(&data[offset + 4..offset + 8]) {
            total += size;
        }
        offset += size;
    }
    (offset == end).then_some(total)
}
