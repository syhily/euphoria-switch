use yu_format::movie::*;

#[test]
fn mpeg1_pack_header() {
    assert_eq!(
        probe_codec(&[0x00, 0x00, 0x01, 0xba, 0x21]),
        MovieCodec::Mpeg1
    );

    assert_eq!(
        probe_codec(&[0x00, 0x00, 0x01, 0xba, 0x2f]),
        MovieCodec::Mpeg1
    );
}

#[test]
fn mpeg2_pack_header() {
    assert_eq!(
        probe_codec(&[0x00, 0x00, 0x01, 0xba, 0x44]),
        MovieCodec::Mpeg2
    );
}

#[test]
fn other_and_truncated() {
    assert_eq!(probe_codec(b"RIFF\x00\x00\x00\x00AVI "), MovieCodec::Other);

    assert_eq!(probe_codec(&[0x00, 0x00, 0x01, 0xba]), MovieCodec::Other);
    assert_eq!(probe_codec(b""), MovieCodec::Other);
}

#[test]
fn official_codes_round_trip() {
    for code in [0i64, 1, 2, 0xff] {
        assert_eq!(MovieCodec::from_official(code).official_code(), code);
    }
    assert_eq!(MovieCodec::Other.official_code(), 255);
}

#[test]
fn sdk_sample_is_mpeg1() {
    let Ok(root) = std::env::var("YURIS_SAMPLE_SDK0495") else {
        if std::env::var("YURIS_REQUIRE_SAMPLES").ok().as_deref() == Some("1") {
            panic!("YURIS_REQUIRE_SAMPLES=1 but YURIS_SAMPLE_SDK0495 is not set");
        }
        return;
    };
    let path = format!("{root}/data/pac/op_movie.mpg");
    let Ok(bytes) = std::fs::read(&path) else {
        if std::env::var("YURIS_REQUIRE_SAMPLES").ok().as_deref() == Some("1") {
            panic!("YURIS_REQUIRE_SAMPLES=1 but {path} is missing");
        }
        return;
    };
    let head = &bytes[..bytes.len().min(PROBE_BYTES)];
    assert_eq!(probe_codec(head), MovieCodec::Mpeg1, "{path}");
}
