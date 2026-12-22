use yu_format::movie::mpeg::MovieCodec;
use yu_format::movie::mpeg::probe_codec;

#[test]
fn mpeg1_pack_header() {
    assert_eq!(probe_codec(&[0x00, 0x00, 0x01, 0xba, 0x21]), MovieCodec::Mpeg1);

    assert_eq!(probe_codec(&[0x00, 0x00, 0x01, 0xba, 0x2f]), MovieCodec::Mpeg1);
}

#[test]
fn mpeg2_pack_header() {
    assert_eq!(probe_codec(&[0x00, 0x00, 0x01, 0xba, 0x44]), MovieCodec::Mpeg2);
}

#[test]
fn other_and_truncated() {
    assert_eq!(probe_codec(b"RIFF\x00\x00\x00\x00AVI "), MovieCodec::Other);

    assert_eq!(probe_codec(&[0x00, 0x00, 0x01, 0xba]), MovieCodec::Other);
    assert_eq!(probe_codec(b""), MovieCodec::Other);
}
