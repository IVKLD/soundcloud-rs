use bytes::Bytes;
use futures::{Stream, StreamExt};

use super::{
    fmp4_box::{box_size, scaled_ticks},
    fmp4_mehd::insert_mehd,
};
use crate::models::error::Error;

pub(crate) fn parse_extinf_seconds(value: &str) -> Option<f64> {
    value
        .split(',')
        .next()
        .and_then(|part| part.trim().parse::<f64>().ok())
        .filter(|seconds| seconds.is_finite() && *seconds > 0.0)
}

pub(crate) fn fmp4_init_end(data: &[u8]) -> Option<usize> {
    if data.get(4..8) != Some(b"ftyp") {
        return None;
    }
    let mut offset = 0;
    while offset + 8 <= data.len() {
        let size = box_size(data, offset, data.len())?;
        if &data[offset + 4..offset + 8] == b"moov" {
            return Some(offset + size);
        }
        offset += size;
    }
    None
}

pub(crate) async fn prepare_first_segment<S>(
    first: Bytes,
    source: &mut S,
    duration_seconds: f64,
) -> Result<(Bytes, Option<Bytes>), Error>
where
    S: Stream<Item = Result<Bytes, Error>> + Unpin,
{
    let mut data = first.to_vec();
    while data.len() < 8 {
        match next_chunk(source).await? {
            Some(chunk) => data.extend_from_slice(&chunk),
            None => break,
        }
    }
    if data.get(4..8) != Some(b"ftyp") {
        return Ok((Bytes::from(data), None));
    }
    let split = loop {
        if let Some(end) = fmp4_init_end(&data) {
            break end;
        }
        match next_chunk(source).await? {
            Some(chunk) => data.extend_from_slice(&chunk),
            None => break data.len(),
        }
    };
    let leftover = (split < data.len()).then(|| Bytes::copy_from_slice(&data[split..]));
    let init = Bytes::copy_from_slice(&data[..split]);
    Ok((patch_fmp4_duration(init, duration_seconds), leftover))
}

async fn next_chunk<S>(source: &mut S) -> Result<Option<Bytes>, Error>
where
    S: Stream<Item = Result<Bytes, Error>> + Unpin,
{
    match source.next().await {
        Some(Ok(chunk)) if chunk.is_empty() => Ok(None),
        Some(Ok(chunk)) => Ok(Some(chunk)),
        Some(Err(err)) => Err(err),
        None => Ok(None),
    }
}

pub(crate) fn patch_fmp4_duration(chunk: Bytes, duration_seconds: f64) -> Bytes {
    if !duration_seconds.is_finite() || duration_seconds <= 0.0 || chunk.get(4..8) != Some(b"ftyp")
    {
        return chunk;
    }
    let mut data = chunk.to_vec();
    let end = data.len();
    let mut offset = 0;
    while offset + 8 <= end {
        let Some(size) = box_size(&data, offset, end) else {
            break;
        };
        if &data[offset + 4..offset + 8] == b"moov" {
            patch_boxes(&mut data, offset + 8, offset + size, duration_seconds, None);
            let timescale = mvhd_timescale(&data[offset + 8..offset + size]);
            if let Some(timescale) = timescale {
                insert_mehd(
                    &mut data,
                    offset,
                    offset + size,
                    duration_seconds,
                    timescale,
                );
            }
        }
        offset += size;
    }
    Bytes::from(data)
}

fn mvhd_timescale(moov_body: &[u8]) -> Option<u32> {
    let mut offset = 0;
    while offset + 8 <= moov_body.len() {
        let size = box_size(moov_body, offset, moov_body.len())?;
        if &moov_body[offset + 4..offset + 8] == b"mvhd" {
            return timed_box_timescale(&moov_body[offset..offset + size]);
        }
        offset += size;
    }
    None
}

fn patch_boxes(
    data: &mut [u8],
    start: usize,
    end: usize,
    duration_seconds: f64,
    mut movie_timescale: Option<u32>,
) {
    let mut offset = start;
    while offset + 8 <= end {
        let Some(size) = box_size(data, offset, end) else {
            break;
        };
        let box_end = offset + size;
        let btype = [
            data[offset + 4],
            data[offset + 5],
            data[offset + 6],
            data[offset + 7],
        ];
        match &btype {
            b"mvhd" => {
                if let Some(timescale) =
                    patch_timed_box(&mut data[offset..box_end], duration_seconds)
                {
                    movie_timescale = Some(timescale);
                }
            }
            b"mdhd" => {
                patch_timed_box(&mut data[offset..box_end], duration_seconds);
            }
            b"tkhd" => {
                if let Some(timescale) = movie_timescale {
                    patch_box_duration(
                        &mut data[offset..box_end],
                        duration_seconds,
                        timescale,
                        28,
                        36,
                    );
                }
            }
            b"mehd" => {
                if let Some(timescale) = movie_timescale {
                    patch_box_duration(
                        &mut data[offset..box_end],
                        duration_seconds,
                        timescale,
                        12,
                        12,
                    );
                }
            }
            b"trak" | b"mdia" | b"mvex" => {
                patch_boxes(data, offset + 8, box_end, duration_seconds, movie_timescale);
            }
            _ => {}
        }
        offset = box_end;
    }
}

fn patch_timed_box(box_data: &mut [u8], duration_seconds: f64) -> Option<u32> {
    let timescale = timed_box_timescale(box_data)?;
    if timescale != 0 {
        let (offset, len) = match *box_data.get(8)? {
            0 => (24, 4),
            1 => (32, 8),
            _ => return Some(timescale),
        };
        write_zero_ticks(box_data, offset, len, duration_seconds, timescale);
    }
    Some(timescale)
}

fn timed_box_timescale(box_data: &[u8]) -> Option<u32> {
    match *box_data.get(8)? {
        0 => Some(u32::from_be_bytes(box_data.get(20..24)?.try_into().ok()?)),
        1 => Some(u32::from_be_bytes(box_data.get(28..32)?.try_into().ok()?)),
        _ => None,
    }
}

fn patch_box_duration(
    box_data: &mut [u8],
    duration_seconds: f64,
    timescale: u32,
    v0_offset: usize,
    v1_offset: usize,
) {
    if timescale == 0 {
        return;
    }
    match box_data.get(8).copied() {
        Some(0) => write_zero_ticks(box_data, v0_offset, 4, duration_seconds, timescale),
        Some(1) => write_zero_ticks(box_data, v1_offset, 8, duration_seconds, timescale),
        _ => {}
    }
}

fn write_zero_ticks(
    box_data: &mut [u8],
    offset: usize,
    len: usize,
    duration_seconds: f64,
    timescale: u32,
) {
    let Some(slice) = box_data.get_mut(offset..offset + len) else {
        return;
    };
    if slice.iter().any(|&byte| byte != 0) {
        return;
    }
    let ticks = scaled_ticks(duration_seconds, timescale);
    match len {
        4 => slice.copy_from_slice(&(ticks.min(u64::from(u32::MAX)) as u32).to_be_bytes()),
        8 => slice.copy_from_slice(&ticks.to_be_bytes()),
        _ => {}
    }
}
