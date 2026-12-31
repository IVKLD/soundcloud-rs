pub(crate) fn mp4_box(kind: &[u8; 4], payload: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(8 + payload.len());
    out.extend_from_slice(&((8 + payload.len()) as u32).to_be_bytes());
    out.extend_from_slice(kind);
    out.extend_from_slice(payload);
    out
}

pub(crate) fn timed_box(kind: &[u8; 4], version: u8, timescale: u32, duration: u64) -> Vec<u8> {
    let mut payload = vec![0u8; if version == 0 { 20 } else { 32 }];
    payload[0] = version;
    if version == 0 {
        payload[12..16].copy_from_slice(&timescale.to_be_bytes());
        payload[16..20].copy_from_slice(&(duration as u32).to_be_bytes());
    } else {
        payload[20..24].copy_from_slice(&timescale.to_be_bytes());
        payload[24..32].copy_from_slice(&duration.to_be_bytes());
    }
    mp4_box(kind, &payload)
}

pub(crate) fn tkhd_box(version: u8, duration: u64) -> Vec<u8> {
    let mut payload = vec![0u8; if version == 0 { 24 } else { 36 }];
    payload[0] = version;
    if version == 0 {
        payload[20..24].copy_from_slice(&(duration as u32).to_be_bytes());
    } else {
        payload[28..36].copy_from_slice(&duration.to_be_bytes());
    }
    mp4_box(b"tkhd", &payload)
}

pub(crate) fn mehd_box(version: u8, duration: u64) -> Vec<u8> {
    let mut payload = vec![0u8; if version == 0 { 8 } else { 12 }];
    payload[0] = version;
    if version == 0 {
        payload[4..8].copy_from_slice(&(duration as u32).to_be_bytes());
    } else {
        payload[4..12].copy_from_slice(&duration.to_be_bytes());
    }
    mp4_box(b"mehd", &payload)
}

pub(crate) fn init_segment(version: u8, durations: [u64; 4]) -> Vec<u8> {
    let ftyp = mp4_box(b"ftyp", b"isom\0\0\0\0isom");
    let mvhd = timed_box(b"mvhd", version, 1000, durations[0]);
    let tkhd = tkhd_box(version, durations[1]);
    let mdhd = timed_box(b"mdhd", version, 44100, durations[2]);
    let mdia = mp4_box(b"mdia", &mdhd);
    let mut trak_body = tkhd;
    trak_body.extend_from_slice(&mdia);
    let trak = mp4_box(b"trak", &trak_body);
    let mehd = mehd_box(version, durations[3]);
    let mvex = mp4_box(b"mvex", &mehd);
    let mut moov_body = mvhd;
    moov_body.extend_from_slice(&trak);
    moov_body.extend_from_slice(&mvex);
    let moov = mp4_box(b"moov", &moov_body);
    let mut out = ftyp;
    out.extend_from_slice(&moov);
    out
}

pub(crate) fn init_without_mehd(extra: Vec<u8>) -> Vec<u8> {
    let mvhd = timed_box(b"mvhd", 0, 1000, 0);
    let mdhd = timed_box(b"mdhd", 0, 44100, 0);
    let mut trak_body = tkhd_box(0, 0);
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

pub(crate) fn find_box(data: &[u8], kind: &[u8; 4]) -> Option<usize> {
    data.windows(4)
        .position(|window| window == kind)
        .and_then(|type_offset| type_offset.checked_sub(4))
}

pub(crate) fn box_offset(data: &[u8], kind: &[u8; 4]) -> usize {
    find_box(data, kind).expect("box type")
}

pub(crate) fn read_u32(data: &[u8], offset: usize) -> u32 {
    u32::from_be_bytes(data[offset..offset + 4].try_into().unwrap())
}

pub(crate) fn read_u64(data: &[u8], offset: usize) -> u64 {
    u64::from_be_bytes(data[offset..offset + 8].try_into().unwrap())
}

pub(crate) fn count_box(data: &[u8], kind: &[u8; 4]) -> usize {
    data.windows(4).filter(|window| *window == kind).count()
}
