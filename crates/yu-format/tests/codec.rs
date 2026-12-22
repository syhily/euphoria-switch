#![allow(clippy::unwrap_used)]

use yu_format::Codec;

#[test]
fn every_valid_cp932_code_roundtrips() {
    let codec = Codec;
    let mut count = 0usize;
    for lead in 0x80u8..=0xff {
        if let Some((ch, width)) = codec.next_char(&[lead], 0) {
            assert_eq!(width, 1, "0x{lead:02X}");
            let text = ch.to_string();
            assert_eq!(codec.decode(&[lead], b"t").unwrap(), text);
            let encoded = codec.encode(&text, b"t").unwrap();
            assert_eq!(codec.decode(&encoded, b"t").unwrap(), text);
            count += 1;
        }
        if !codec.is_lead(lead) {
            continue;
        }
        for trail in 0x00u8..=0xff {
            if let Some((ch, width)) = codec.next_char(&[lead, trail], 0) {
                assert_eq!(width, 2, "{lead:02X} {trail:02X}");
                assert!(codec.forms_two_byte(lead, trail));
                assert_eq!(codec.char_len_at(&[lead, trail], 0), 2);
                let text = ch.to_string();
                assert_eq!(codec.decode(&[lead, trail], b"t").unwrap(), text);
                let encoded = codec.encode(&text, b"t").unwrap();
                assert_eq!(codec.decode(&encoded, b"t").unwrap(), text);
                count += 1;
            } else {
                assert!(
                    codec.decode(&[lead, trail], b"t").is_err(),
                    "{lead:02X} {trail:02X} must be invalid"
                );
            }
        }
    }
    assert!(count > 9_000, "only {count} cp932 codes decoded");
}

#[test]
fn halfwidth_and_ascii_and_japanese_punctuation_roundtrip() {
    let codec = Codec;
    assert_eq!(codec.decode(b"abc", b"t").unwrap(), "abc");
    assert_eq!(codec.encode("abc", b"t").unwrap(), b"abc");
    assert_eq!(codec.decode(&[0xa1, 0xdf], b"t").unwrap().chars().count(), 2);
    for s in ["日本語、カタカナ。漢字「」。！？", "euphoria ＨＤリマスター", "中文"] {
        let bytes = codec.encode(s, b"t").unwrap();
        assert_eq!(codec.decode(&bytes, b"t").unwrap(), s);
        assert_eq!(codec.encode_lossy(s), bytes);
    }
}

#[test]
fn invalid_sequences_report_the_offset_and_unmappable_errors() {
    let codec = Codec;
    let err = codec.decode(&[0x82, 0xa0, 0x81], b"t").unwrap_err();
    assert_eq!(err.code, yu_format::code::CODEC_INVALID);
    assert!(err.detail.contains("0x81"), "{}", err.detail);
    assert!(codec.decode(&[0x82, 0xa0, 0x81, 0x20], b"t").is_err());
    assert!(codec.decode(&[0x81, 0xad], b"t").is_err());

    let (chars, invalid) = codec.decode_lossy(&[0x82, 0xa0, 0x81, 0x7f, 0x41]);
    assert_eq!(chars, ['あ', char::REPLACEMENT_CHARACTER, 'A']);
    assert_eq!(invalid, 1);

    let err = codec.encode("𠀀", b"origin").unwrap_err();
    assert!(format!("{err:?}").contains("offset: 0"), "{err:?}");
    assert!(!codec.can_encode('𠀀'));
    assert!(codec.can_encode('中'));
    assert_eq!(codec.encode_lossy("A𠀀あ"), b"A?\x82\xa0");
}
