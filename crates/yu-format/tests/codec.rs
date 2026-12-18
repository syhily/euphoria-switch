use yu_format::code;
use yu_format::codec::{auto, Codec};

fn every_valid_code_roundtrips(codec: Codec, minimum: usize) {
    let mut checked = 0usize;
    for lead in 0x80u8..=0xff {
        match codec.next_char(&[lead], 0) {
            Some((ch, width)) => {
                assert_eq!(width, 1, "{codec:?} 0x{lead:02X}");
                let text = ch.to_string();
                assert_eq!(codec.decode(&[lead], b"t").unwrap(), text);
                let re = codec.encode(&text, b"t").unwrap();
                assert_eq!(codec.decode(&re, b"t").unwrap(), text);
                checked += 1;
            }
            None => assert!(
                codec.decode(&[lead], b"t").is_err(),
                "{codec:?} 0x{lead:02X} must be invalid"
            ),
        }
        if !codec.is_lead(lead) {
            continue;
        }
        for trail in 0x00u8..=0xff {
            let Some((ch, width)) = codec.next_char(&[lead, trail], 0) else {
                assert!(
                    codec.decode(&[lead, trail], b"t").is_err(),
                    "{codec:?} {lead:02X} {trail:02X} must be invalid"
                );
                continue;
            };
            assert_eq!(width, 2, "{codec:?} {lead:02X} {trail:02X}");
            assert!(codec.forms_two_byte(lead, trail), "{lead:02X} {trail:02X}");
            assert_eq!(codec.char_len_at(&[lead, trail], 0), 2);
            let text = ch.to_string();
            assert_eq!(codec.decode(&[lead, trail], b"t").unwrap(), text);
            let re = codec.encode(&text, b"t").unwrap();
            assert_eq!(
                codec.decode(&re, b"t").unwrap(),
                text,
                "round trip {lead:02X} {trail:02X}"
            );
            checked += 1;
        }
    }
    assert!(checked >= minimum, "{codec:?} covered only {checked} codes");
}

#[test]
fn every_valid_cp932_code_roundtrips() {
    every_valid_code_roundtrips(Codec::Cp932, 9000);
}

#[test]
fn every_valid_gbk_code_roundtrips() {
    every_valid_code_roundtrips(Codec::Gbk, 20_000);
}

#[test]
fn every_valid_big5_code_roundtrips() {
    every_valid_code_roundtrips(Codec::Big5, 13_000);
}

#[test]
fn every_valid_cp949_code_roundtrips() {
    every_valid_code_roundtrips(Codec::Cp949, 17_000);
}

fn known_bytes(codec: Codec, text: &str, bytes: &[u8]) {
    assert_eq!(codec.encode(text, b"t").unwrap(), bytes);
    assert_eq!(codec.decode(bytes, b"t").unwrap(), text);
}

#[test]
fn windows_byte_vectors_roundtrip() {
    known_bytes(
        Codec::Cp932,
        "あいうえお日本語試用ｱｲ",
        &[
            0x82, 0xa0, 0x82, 0xa2, 0x82, 0xa4, 0x82, 0xa6, 0x82, 0xa8, 0x93, 0xfa, 0x96, 0x7b,
            0x8c, 0xea, 0x8e, 0x8e, 0x97, 0x70, 0xb1, 0xb2,
        ],
    );
    known_bytes(
        Codec::Gbk,
        "中文测试",
        &[0xd6, 0xd0, 0xce, 0xc4, 0xb2, 0xe2, 0xca, 0xd4],
    );
    known_bytes(
        Codec::Big5,
        "繁體中文",
        &[0xc1, 0x63, 0xc5, 0xe9, 0xa4, 0xa4, 0xa4, 0xe5],
    );
    known_bytes(
        Codec::Cp949,
        "한글테스트",
        &[0xc7, 0xd1, 0xb1, 0xdb, 0xc5, 0xd7, 0xbd, 0xba, 0xc6, 0xae],
    );
    known_bytes(Codec::Cp1252, "é — €", &[0xe9, 0x20, 0x97, 0x20, 0x80]);
}

#[test]
fn invalid_sequences_report_the_offset() {
    let err = Codec::Cp932.decode(&[0x82, 0xa0, 0x81], b"t").unwrap_err();
    assert_eq!(err.code, code::CODEC_INVALID);
    assert!(err.detail.contains("0x81"), "{}", err.detail);
    let err = Codec::Cp932
        .decode(&[0x82, 0xa0, 0x81, 0x20], b"t")
        .unwrap_err();
    assert!(err.detail.contains("0x81"), "{}", err.detail);
    assert!(Codec::Gbk.decode(&[0x81, 0x30, 0x81, 0x30], b"t").is_err());
    assert!(Codec::Big5.decode(&[0x81, 0x80], b"t").is_err());
    assert!(Codec::Cp1252.decode(&[0x41, 0x81], b"t").is_ok());

    let (chars, invalid) = Codec::Cp932.decode_lossy(&[0x82, 0xa0, 0x81, 0x7f, 0x41]);
    assert_eq!(chars, ['あ', char::REPLACEMENT_CHARACTER, 'A']);
    assert_eq!(invalid, 1);
}

#[test]
fn every_decodable_character_encodes_back() {
    for codec in [Codec::Cp932, Codec::Big5] {
        let ch = codec
            .decode(&[0xf0, 0x40], b"t")
            .unwrap()
            .chars()
            .next()
            .unwrap();
        let re = codec.encode(&ch.to_string(), b"t").unwrap();
        assert_eq!(codec.decode(&re, b"t").unwrap(), ch.to_string());
    }
}

#[test]
fn unmappable_characters_are_reported() {
    let err = Codec::Cp1252.encode("中文", b"t").unwrap_err();
    assert_eq!(err.code, code::CODEC_INVALID);
    assert_eq!(Codec::Cp1252.encode_lossy("a中b"), b"a?b");
    assert!(!Codec::Cp1252.can_encode('中'));
    assert!(Codec::Cp932.can_encode('あ'));
    assert_eq!(Codec::Cp932.encode_char('あ'), Some(0xa082));
    assert_eq!(Codec::Cp932.encode_char('A'), Some(0x41));
    assert_eq!(Codec::Utf8.encode_char('あ'), None);
}

#[test]
fn cp1252_spanish_roundtrip() {
    let codec = Codec::Cp1252;
    let text = "¿Dónde está el niño? ¡Sí! € — “cita”";
    let bytes = codec.encode(text, b"t").unwrap();
    assert_eq!(codec.decode(&bytes, b"t").unwrap(), text);
    assert_eq!(bytes[0], 0xbf, "¿ = 0xBF");
    assert_eq!(codec.char_len_at(&bytes, 0), 1);
    assert!(!codec.is_lead(0xe9));
    assert!(codec.encode("中文", b"t").is_err());
}

#[test]
fn cp949_korean_roundtrip_and_trail_ranges() {
    let codec = Codec::Cp949;
    let text = "게임 콘텐츠를 종료합니다. 계속하시겠습니까?";
    let bytes = codec.encode(text, b"t").unwrap();
    assert_eq!(codec.decode(&bytes, b"t").unwrap(), text);
    assert!(codec.is_lead(0x81));
    assert!(codec.is_lead(0xfe));
    assert!(!codec.is_lead(0x80));
    assert!(!codec.is_trail(0x40));
    assert!(codec.is_trail(0x41));
    assert!(codec.is_trail(0x5a));
    assert!(!codec.is_trail(0x5b));
    assert!(!codec.is_trail(0x60));
    assert!(codec.is_trail(0x61));
    assert!(codec.is_trail(0x7a));
    assert!(!codec.is_trail(0x7b));
    assert!(codec.is_trail(0x81));
    assert!(codec.is_trail(0xfe));
}

#[test]
fn utf8_roundtrip_and_stepping() {
    let codec = Codec::Utf8;
    let text = "終了確認|ルビ設定開始文字が不正です。abc｜😀";
    let bytes = codec.encode(text, b"t").unwrap();
    assert_eq!(codec.decode(&bytes, b"t").unwrap(), text);
    let mut offset = 0usize;
    let mut chars = 0usize;
    while offset < bytes.len() {
        let (ch, width) = codec
            .next_char(&bytes, offset)
            .unwrap_or_else(|| panic!("offset {offset} should decode"));
        assert_eq!(width, ch.len_utf8(), "width of {ch:?}");
        assert_eq!(codec.char_len_at(&bytes, offset), width);
        offset += width;
        chars += 1;
    }
    assert_eq!(chars, text.chars().count());
    assert_eq!(codec.char_len_at("｜".as_bytes(), 0), 3);
    assert_eq!(codec.char_len_at("😀".as_bytes(), 0), 4);
    assert_eq!(codec.char_len_at(b"a", 0), 1);

    assert!(codec.decode(&[0xe3, 0x81], b"t").is_err());
    assert!(codec.decode(&[0x80], b"t").is_err());
    assert!(codec.next_char(&[0xe3, 0x81], 0).is_none());

    assert_eq!(codec.encode_char('A'), Some(0x41));
    assert_eq!(codec.encode_char('終'), None);
    assert!(codec.can_encode('終'));
}

#[test]
fn names_resolve_to_codecs() {
    assert_eq!(Codec::from_name("shift_jis").unwrap(), Codec::Cp932);
    assert_eq!(Codec::from_name("gb2312").unwrap(), Codec::Gbk);
    assert_eq!(Codec::from_name("euc-kr").unwrap(), Codec::Cp949);
    assert_eq!(Codec::from_name("windows-1252").unwrap(), Codec::Cp1252);
    let err = Codec::from_name("latin1").unwrap_err();
    assert_eq!(err.code, code::CODEC_NAME);
    assert!(err.detail.contains("cp932, gbk, big5, cp949, cp1252, utf8"));
}

#[test]
fn auto_detects_utf8() {
    let jp = "ゲームコンテンツを終了します。".as_bytes();
    assert_eq!(auto::detect(&[jp]).codec, Codec::Utf8);
    assert_eq!(auto::detect(&[b"SCORE=100"]).codec, Codec::Cp932);

    let bad: &[u8] = &[0x83, 0x65, 0x83, 0x58, 0x83, 0x67];
    assert_ne!(auto::detect(&[bad]).codec, Codec::Utf8);
}
