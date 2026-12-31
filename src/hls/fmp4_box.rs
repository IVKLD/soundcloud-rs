pub(crate) fn scaled_ticks(duration_seconds: f64, timescale: u32) -> u64 {
    let ticks = (duration_seconds * f64::from(timescale)).round();
    if !ticks.is_finite() || ticks <= 0.0 {
        0
    } else {
        ticks.min(u64::MAX as f64) as u64
    }
}

pub(crate) fn box_size(data: &[u8], offset: usize, end: usize) -> Option<usize> {
    let raw = u32::from_be_bytes(data.get(offset..offset + 4)?.try_into().ok()?);
    let (size, min_size) = match raw {
        0 => (end.checked_sub(offset)?, 8),
        1 => {
            let large = u64::from_be_bytes(data.get(offset + 8..offset + 16)?.try_into().ok()?);
            (usize::try_from(large).ok()?, 16)
        }
        size => (size as usize, 8),
    };
    (size >= min_size && offset.checked_add(size)? <= end).then_some(size)
}
