use crate::{
    hls::{ByteRange, Playlist},
    models::error::Error,
};

const BASE_URL: &str = "https://cdn.example/track/media/0-100/playlist.m3u8";

fn manifest_with_key(key_line: &str) -> String {
    format!(
        "#EXTM3U\n\
         #EXT-X-MAP:URI=\"init.mp4\"\n\
         {key_line}\n\
         #EXTINF:10,\n\
         segment-0.m4s\n\
         #EXT-X-ENDLIST\n"
    )
}

fn unsupported(manifest: &str) -> String {
    match Playlist::parse(manifest, BASE_URL) {
        Err(Error::UnsupportedHlsEncryption(method)) => method,
        other => panic!("expected UnsupportedEncryption, got {other:?}"),
    }
}

#[test]
fn rejects_drm_and_non_identity_keys() {
    for line in [
        "#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"skd://abc\",KEYFORMAT=\"com.apple.streamingkeydelivery\"",
        "#EXT-X-KEY:METHOD=SAMPLE-AES-CTR,URI=\"data:text/plain;base64,AAAA\"",
        "#EXT-X-KEY:METHOD=SAMPLE-AES,URI=\"https://keys.example/key\",KEYFORMAT=\"identity\"",
        "#EXT-X-SESSION-KEY:METHOD=AES-128,URI=\"skd://abc\",KEYFORMAT=\"com.apple.streamingkeydelivery\"",
        "#EXT-X-KEY:METHOD=AES-128,URI=\"https://keys.example/key\",KEYFORMAT=\"com.widevine.alpha\"",
        "#EXT-X-KEY:METHOD=AES-128,URI=\"skd://key-id\"",
    ] {
        assert!(
            matches!(
                Playlist::parse(&manifest_with_key(line), BASE_URL),
                Err(Error::DrmProtected)
            ),
            "line: {line}"
        );
    }
}

#[test]
fn rejects_unsupported_encryption_methods() {
    let aes = "#EXT-X-KEY:METHOD=AES-128,URI=\"https://keys.example/key\",KEYFORMAT=\"identity\"";
    assert_eq!(unsupported(&manifest_with_key(aes)), "AES-128");
    assert_eq!(
        unsupported(&manifest_with_key(
            "#EXT-X-KEY:METHOD=FOO-CIPHER,URI=\"https://keys.example/key\",KEYFORMAT=\"identity\""
        )),
        "FOO-CIPHER"
    );
    assert_eq!(
        unsupported(&manifest_with_key("#ext-x-key:method=aes-128,uri=\"/key\"")),
        "AES-128"
    );
    for line in [
        "#EXT-X-KEY",
        "#EXT-X-KEY:",
        "#EXT-X-KEY:URI=\"https://keys.example/key\"",
        "#EXT-X-KEY:METHOD=\"\"",
    ] {
        assert_eq!(unsupported(&manifest_with_key(line)), "<missing>");
    }
    let mixed = format!("#EXTM3U\n#EXT-X-KEY:METHOD=NONE\n{aes}\n#EXTINF:10,\nseg.m4s\n");
    assert_eq!(unsupported(&mixed), "AES-128");
    let master = "#EXTM3U\n\
                  #EXT-X-SESSION-KEY:METHOD=AES-128,URI=\"https://keys.example/key\",KEYFORMAT=\"identity\"\n\
                  #EXT-X-STREAM-INF:BANDWIDTH=128000\nmedia.m3u8\n";
    assert_eq!(unsupported(master), "AES-128");
}

#[test]
fn parses_quoted_attributes_and_method_none() {
    let manifest = manifest_with_key(
        "#EXT-X-KEY:METHOD=NONE, URI=\"https://keys.example/key?a=1,2\", KEYFORMAT = \"identity\"",
    );
    let playlist = Playlist::parse(&manifest, BASE_URL).expect("plain manifest");
    assert_eq!(playlist.segments.len(), 2);
    assert_eq!(
        playlist.segments[0].url,
        "https://cdn.example/track/media/0-100/init.mp4"
    );
    assert_eq!(
        playlist.segments[1].url,
        "https://cdn.example/track/media/0-100/segment-0.m4s"
    );
}

#[test]
fn parses_plain_manifest_relative_urls_and_nested() {
    let manifest = "#EXTM3U\n#EXTINF:5.0,\nseg0.m4s\n#EXTINF:5.0,\nhttps://cdn.example/seg1.m4s\n";
    let playlist = Playlist::parse(manifest, BASE_URL).expect("manifest");
    assert_eq!(playlist.segments.len(), 2);
    assert_eq!(
        playlist.segments[0].url,
        "https://cdn.example/track/media/0-100/seg0.m4s"
    );
    assert_eq!(playlist.segments[1].url, "https://cdn.example/seg1.m4s");
    assert_eq!(playlist.total_size, None);

    assert!(matches!(
        Playlist::parse("#EXTM3U\n", BASE_URL),
        Err(Error::EmptyHlsPlaylist)
    ));
    let nested = Playlist::parse("https://cdn.example/nested.m3u8", BASE_URL).expect("nested");
    assert_eq!(
        nested.single_nested_playlist_url(),
        Some("https://cdn.example/nested.m3u8")
    );
    assert!(Playlist::is_hls_url("https://cdn.example/PLAY.M3U8?x=1"));
    assert!(!Playlist::is_hls_url("https://cdn.example/audio.m4s"));
}

#[test]
fn sums_extinf_segment_durations() {
    let manifest = "#EXTM3U\n\
                    #EXT-X-MAP:URI=\"init.mp4\"\n\
                    #EXTINF:10.5,\n\
                    seg0.m4s\n\
                    #EXTINF: 5.25 ,title\n\
                    seg1.m4s\n\
                    #EXTINF:-1,\n\
                    seg2.m4s\n\
                    #EXTINF:NaN,\n\
                    seg3.m4s\n\
                    #EXT-X-ENDLIST\n";
    let playlist = Playlist::parse(manifest, BASE_URL).expect("manifest");
    assert_eq!(playlist.duration_seconds, Some(15.75));

    let without_extinf = Playlist::parse("#EXTM3U\nseg.m4s\n", BASE_URL).expect("manifest");
    assert_eq!(without_extinf.duration_seconds, None);
}

#[test]
fn normalizes_media_ranges() {
    let inclusive = "#EXTM3U\n#EXTINF:5,\nmedia/0/99/a.m4s\n#EXTINF:5,\nmedia/100/199/b.m4s\n";
    let playlist = Playlist::parse(inclusive, "https://cdn.example/x.m3u8").expect("inclusive");
    assert_eq!(playlist.total_size, Some(200));
    assert_eq!(playlist.segments[0].byte_range, Some((0, 99)));
    assert_eq!(playlist.segments[1].upstream_range, Some((100, 199)));

    let exclusive = "#EXTM3U\nmedia/0/100/a.m4s\nmedia/100/200/b.m4s\n";
    let playlist = Playlist::parse(exclusive, "https://cdn.example/x.m3u8").expect("exclusive");
    assert_eq!(playlist.total_size, Some(200));
    assert_eq!(playlist.segments[0].byte_range, Some((0, 99)));
    assert_eq!(playlist.segments[1].byte_range, Some((100, 199)));

    let invalid = "#EXTM3U\nmedia/5/10/a.m4s\nmedia/11/20/b.m4s\n";
    let playlist = Playlist::parse(invalid, "https://cdn.example/x.m3u8").expect("invalid");
    assert_eq!(playlist.total_size, None);
    assert_eq!(playlist.segments[0].byte_range, None);
}

#[test]
fn parses_byte_ranges() {
    assert_eq!(ByteRange::parse(None, 100), ByteRange::Full);
    assert_eq!(ByteRange::parse(Some("items=0-1"), 100), ByteRange::Full);
    assert_eq!(
        ByteRange::parse(Some("bytes=0-1,4-5"), 100),
        ByteRange::Full
    );
    assert_eq!(
        ByteRange::parse(Some("bytes=10-19"), 100),
        ByteRange::Partial(10, 19)
    );
    assert_eq!(
        ByteRange::parse(Some("bytes=90-"), 100),
        ByteRange::Partial(90, 99)
    );
    assert_eq!(
        ByteRange::parse(Some("bytes=-10"), 100),
        ByteRange::Partial(90, 99)
    );
    assert_eq!(
        ByteRange::parse(Some("bytes=-500"), 100),
        ByteRange::Partial(0, 99)
    );
    assert_eq!(
        ByteRange::parse(Some("bytes=90-500"), 100),
        ByteRange::Partial(90, 99)
    );
    for (header, total) in [
        ("bytes=50-10", 100),
        ("bytes=100-", 100),
        ("bytes=0-", 0),
        ("bytes=-0", 100),
        ("bytes=x-y", 100),
    ] {
        assert_eq!(
            ByteRange::parse(Some(header), total),
            ByteRange::Unsatisfiable,
            "{header}"
        );
    }
}
