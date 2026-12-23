#![allow(clippy::unwrap_used)]

#[test]
fn every_valid_cp932_code_roundtrips() {
    let mut count = 0usize;
    for lead in 0x80u8..=0xff {
        if let Some((ch, width)) = yu_format::codec::next_char(&[lead], 0) {
            assert_eq!(width, 1, "0x{lead:02X}");
            let text = ch.to_string();
            assert_eq!(yu_format::codec::decode(&[lead], b"t").unwrap(), text);
            let encoded = yu_format::codec::encode(&text, b"t").unwrap();
            assert_eq!(yu_format::codec::decode(&encoded, b"t").unwrap(), text);
            count += 1;
        }
        if !yu_format::codec::is_lead(lead) {
            continue;
        }
        for trail in 0x00u8..=0xff {
            if let Some((ch, width)) = yu_format::codec::next_char(&[lead, trail], 0) {
                assert_eq!(width, 2, "{lead:02X} {trail:02X}");
                assert!(yu_format::codec::is_lead(lead) && yu_format::codec::is_trail(trail));
                assert_eq!(yu_format::codec::char_len_at(&[lead, trail], 0), 2);
                let text = ch.to_string();
                assert_eq!(yu_format::codec::decode(&[lead, trail], b"t").unwrap(), text);
                let encoded = yu_format::codec::encode(&text, b"t").unwrap();
                assert_eq!(yu_format::codec::decode(&encoded, b"t").unwrap(), text);
                count += 1;
            } else {
                assert!(
                    yu_format::codec::decode(&[lead, trail], b"t").is_err(),
                    "{lead:02X} {trail:02X} must be invalid"
                );
            }
        }
    }
    assert!(count > 9_000, "only {count} cp932 codes decoded");
}

#[test]
fn halfwidth_and_ascii_and_japanese_punctuation_roundtrip() {
    assert_eq!(yu_format::codec::decode(b"abc", b"t").unwrap(), "abc");
    assert_eq!(yu_format::codec::encode("abc", b"t").unwrap(), b"abc");
    assert_eq!(
        yu_format::codec::decode(&[0xa1, 0xdf], b"t").unwrap().chars().count(),
        2
    );
    for s in ["日本語、カタカナ。漢字「」。！？", "euphoria ＨＤリマスター", "中文"] {
        let bytes = yu_format::codec::encode(s, b"t").unwrap();
        assert_eq!(yu_format::codec::decode(&bytes, b"t").unwrap(), s);
        assert_eq!(yu_format::codec::encode_lossy(s), bytes);
    }
}

#[test]
fn invalid_sequences_report_the_offset_and_unmappable_errors() {
    let err = yu_format::codec::decode(&[0x82, 0xa0, 0x81], b"t").unwrap_err();
    assert_eq!(err.code, yu_format::code::CODEC_INVALID);
    assert!(err.detail.contains("0x81"), "{}", err.detail);
    assert!(yu_format::codec::decode(&[0x82, 0xa0, 0x81, 0x20], b"t").is_err());
    assert!(yu_format::codec::decode(&[0x81, 0xad], b"t").is_err());

    let (chars, invalid) = yu_format::codec::decode_lossy(&[0x82, 0xa0, 0x81, 0x7f, 0x41]);
    assert_eq!(chars, ['あ', char::REPLACEMENT_CHARACTER, 'A']);
    assert_eq!(invalid, 1);

    let err = yu_format::codec::encode("𠀀", b"origin").unwrap_err();
    assert!(format!("{err:?}").contains("offset: 0"), "{err:?}");
    assert!(yu_format::codec::encode_char('𠀀').is_none());
    assert!(yu_format::codec::encode_char('中').is_some());
    assert_eq!(yu_format::codec::encode_lossy("A𠀀あ"), b"A?\x82\xa0");
}

#[test]
fn cp932_ascii_backslash_tilde_and_halfwidth_decode() {
    use yu_format::text::TextCodec;

    assert_eq!(yu_format::codec::decode_lossy(b"A\x82\xB1B"), (vec!['A', 'こ', 'B'], 0));
    assert_eq!(TextCodec::new().decode_char(b"\x82\xB1"), Some('こ'));
    assert_eq!(TextCodec::new().decode_char(b"A"), Some('A'));
    assert_eq!(TextCodec::new().decode_char(&[0x5c]), Some('\\'));
    assert_eq!(TextCodec::new().decode_char(&[0x7e]), Some('~'));
    assert_eq!(TextCodec::new().decode_char(b""), None);
    assert_eq!(TextCodec::new().decode_char(b"AB"), None);
    let bytes = [0x83, 0x47, 0x83, 0x73, 0x83, 0x8d, 0x81, 0x5b, 0x83, 0x4f, 0x81, 0x42];
    assert_eq!(
        yu_format::codec::decode_lossy(&bytes).0,
        vec!['エ', 'ピ', 'ロ', 'ー', 'グ', '。']
    );
}
