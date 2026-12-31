use bytes::Bytes;

use crate::hls::fmp4::{fmp4_init_end, patch_fmp4_duration};

fn mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

fn timed_box(kind: &[u8; 4], timescale: u32) -> Vec<u8> {
    let mut payload = vec![0u8; 20];
    payload[12..16].copy_from_slice(&timescale.to_be_bytes());
    mp4_box(kind, &payload)
}

fn tkhd_box() -> Vec<u8> {
    mp4_box(b"tkhd", &[0u8; 24])
}

fn init_without_mehd(extra: Vec<u8>) -> Vec<u8> {
    let mvhd = timed_box(b"mvhd", 1000);
    let mdhd = timed_box(b"mdhd", 44100);
    let mut trak_body = tkhd_box();
    let mdia = mp4_box(b"mdia", &mdhd);
    trak_body.extend_from_slice(&mdia);
    let trak = mp4_box(b"trak", &trak_body);
    let mvex = mp4_box(b"mvex", &mp4_box(b"trex", &[0u8; 24]));
    let mut moov_body = mvhd;
    moov_body.extend_from_slice(&trak);
    moov_body.extend_from_slice(&mvex);
    moov_body.extend_from_slice(&extra);
    let mut out = mp4_box(b"ftyp", b"isom\0\0\0\0isom");
    out.extend_from_slice(&mp4_box(b"moov", &moov_body));
    out
}

fn read_u32(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap())
}

fn find_box(data: &[u8], kind: &[u8; 4]) -> Option<usize> {
    data.windows(4).position(|window| window == kind)
}

fn count_box(data: &[u8], kind: &[u8; 4]) -> usize {
    data.windows(4).filter(|window| *window == kind).count()
}

#[test]
fn inserts_mehd_without_changing_init_or_media_length() {
    let mut original = init_without_mehd(mp4_box(b"udta", &[0x11; 100]));
    let init_len = original.len();
    original.extend_from_slice(&[0xA5; 64]);

    let patched = patch_fmp4_duration(Bytes::from(original.clone()), 10.25);
    let bytes = patched.as_ref();
    assert_eq!(bytes.len(), original.len());
    assert_eq!(fmp4_init_end(bytes), Some(init_len));
    assert_eq!(&bytes[init_len..], &[0xA5; 64]);

    assert_eq!(
        read_u32(bytes, find_box(bytes, b"mvhd").unwrap() + 20),
        10_250
    );
    assert_eq!(
        read_u32(bytes, find_box(bytes, b"mdhd").unwrap() + 20),
        452_025
    );
    assert_eq!(
        read_u32(bytes, find_box(bytes, b"tkhd").unwrap() + 24),
        10_250
    );
    assert_eq!(find_box(bytes, b"udta"), None);
    assert_eq!(count_box(bytes, b"mehd"), 1);
    assert_eq!(count_box(bytes, b"free"), 1);
    assert_eq!(
        read_u32(bytes, find_box(bytes, b"mehd").unwrap() + 8),
        10_250
    );
    assert_eq!(read_u32(bytes, 20), (init_len - 20) as u32);
}

#[test]
fn skips_mehd_when_no_optional_box_can_be_reclaimed() {
    let original = init_without_mehd(Vec::new());
    let patched = patch_fmp4_duration(Bytes::from(original.clone()), 10.25);
    assert_eq!(patched.len(), original.len());
    assert_eq!(find_box(&patched, b"mehd"), None);
    assert_eq!(
        read_u32(&patched, find_box(&patched, b"mvhd").unwrap() + 20),
        10_250
    );
}

#[test]
fn skips_mehd_when_reclaimed_space_cannot_fit_padding() {
    let original = init_without_mehd(mp4_box(b"udta", &[0x11; 12]));
    let patched = patch_fmp4_duration(Bytes::from(original.clone()), 10.25);
    assert_eq!(patched.len(), original.len());
    assert_eq!(find_box(&patched, b"mehd"), None);
    assert_eq!(count_box(&patched, b"udta"), 1);
}

#[test]
fn patches_existing_mehd_and_keeps_user_data() {
    let mehd = mp4_box(b"mehd", &[0, 0, 0, 0, 0, 0, 0, 0]);
    let original = init_without_mehd(mp4_box(b"udta", &[0x11; 100]));
    let with_mehd = original.clone();
    let mvex_pos = find_box(&with_mehd, b"mvex").unwrap() - 4;
    let mvex_size = read_u32(&with_mehd, mvex_pos) as usize;
    let mut body = Vec::new();
    let trex = &with_mehd[mvex_pos + 8..mvex_pos + mvex_size];
    body.extend_from_slice(&mehd);
    body.extend_from_slice(trex);
    let new_mvex = mp4_box(b"mvex", &body);
    assert_eq!(new_mvex.len(), mvex_size + mehd.len());
    let mut new_data = Vec::new();
    new_data.extend_from_slice(&with_mehd[..mvex_pos]);
    new_data.extend_from_slice(&new_mvex);
    new_data.extend_from_slice(&with_mehd[mvex_pos + mvex_size..]);
    let moov_pos = find_box(&new_data, b"moov").unwrap() - 4;
    let moov_size = read_u32(&new_data, moov_pos) as usize + mehd.len();
    new_data[moov_pos..moov_pos + 4].copy_from_slice(&(moov_size as u32).to_be_bytes());
    let patched = patch_fmp4_duration(Bytes::from(new_data.clone()), 7.5);
    assert_eq!(patched.len(), new_data.len());
    assert_eq!(count_box(&patched, b"mehd"), 1);
    assert_eq!(count_box(&patched, b"udta"), 1);
    assert_eq!(
        read_u32(&patched, find_box(&patched, b"mehd").unwrap() + 8),
        7_500
    );
}
