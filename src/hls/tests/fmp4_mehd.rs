use bytes::Bytes;

use super::support::{count_box, find_box, init_without_mehd, mp4_box, read_u32};
use crate::hls::fmp4::{fmp4_init_end, patch_fmp4_duration};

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
        read_u32(bytes, find_box(bytes, b"mvhd").unwrap() + 24),
        10_250
    );
    assert_eq!(
        read_u32(bytes, find_box(bytes, b"mdhd").unwrap() + 24),
        452_025
    );
    assert_eq!(
        read_u32(bytes, find_box(bytes, b"tkhd").unwrap() + 28),
        10_250
    );
    assert_eq!(find_box(bytes, b"udta"), None);
    assert_eq!(count_box(bytes, b"mehd"), 1);
    assert_eq!(count_box(bytes, b"free"), 1);
    assert_eq!(
        read_u32(bytes, find_box(bytes, b"mehd").unwrap() + 12),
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
        read_u32(&patched, find_box(&patched, b"mvhd").unwrap() + 24),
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
    let mvex_pos = find_box(&with_mehd, b"mvex").unwrap();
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
    let moov_pos = find_box(&new_data, b"moov").unwrap();
    let moov_size = read_u32(&new_data, moov_pos) as usize + mehd.len();
    new_data[moov_pos..moov_pos + 4].copy_from_slice(&(moov_size as u32).to_be_bytes());
    let patched = patch_fmp4_duration(Bytes::from(new_data.clone()), 7.5);
    assert_eq!(patched.len(), new_data.len());
    assert_eq!(count_box(&patched, b"mehd"), 1);
    assert_eq!(count_box(&patched, b"udta"), 1);
    assert_eq!(
        read_u32(&patched, find_box(&patched, b"mehd").unwrap() + 12),
        7_500
    );
}
