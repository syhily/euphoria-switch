use yu_format::codec::{auto, Codec, *};

fn roundtrip_table<const W: usize>(
    codec: Codec,
    table: &TableRef<W>,
    expect_entries: usize,
    aliases: usize,
) {
    let mut checked = 0usize;
    for (r, row) in table.rows.iter().enumerate() {
        let lead = table.lead_lo + r as u8;
        for (c, &unit) in row.iter().enumerate() {
            if unit == 0 {
                continue;
            }
            checked += 1;
            let bytes = [lead, table.trail_lo + c as u8];
            let ch = char::from_u32(u32::from(unit)).unwrap();
            assert_eq!(
                codec.decode(&bytes, b"t").unwrap(),
                ch.to_string(),
                "{bytes:?}"
            );
            let re = codec.encode(ch.to_string().as_str(), b"t").unwrap();
            assert_eq!(
                codec.decode(&re, b"t").unwrap(),
                ch.to_string(),
                "round trip {bytes:?}"
            );
            if aliases == 0 || re == bytes {
                assert_eq!(re, bytes, "byte round trip {bytes:?}");
            }
        }
    }
    assert_eq!(
        checked, expect_entries,
        "entry counts must match the generator audit constants"
    );
}

#[test]
fn full_table_roundtrip_cp932() {
    let (entries, aliases) = Codec::Cp932.table_audit();
    roundtrip_table(Codec::Cp932, &CP932_TABLE, entries, aliases);
}

#[test]
fn full_table_roundtrip_gbk() {
    let (entries, aliases) = Codec::Gbk.table_audit();
    roundtrip_table(Codec::Gbk, &GBK_TABLE, entries, aliases);
}

#[test]
fn full_table_roundtrip_big5() {
    let (entries, aliases) = Codec::Big5.table_audit();
    roundtrip_table(Codec::Big5, &BIG5_TABLE, entries, aliases);
}

#[test]
fn full_table_roundtrip_cp949() {
    let (entries, aliases) = Codec::Cp949.table_audit();
    roundtrip_table(Codec::Cp949, &CP949_TABLE, entries, aliases);
}

#[test]
fn full_table_roundtrip_cp1252() {
    let (entries, _) = Codec::Cp1252.table_audit();
    let mut checked = 0usize;
    for (i, &unit) in CP1252_TABLE.single_high.iter().enumerate() {
        if unit == 0 {
            continue;
        }
        checked += 1;
        let byte = 0x80 + i as u8;
        let ch = char::from_u32(u32::from(unit)).unwrap();
        assert_eq!(Codec::Cp1252.decode(&[byte], b"t").unwrap(), ch.to_string());
        assert_eq!(
            Codec::Cp1252.encode(ch.to_string().as_str(), b"t").unwrap(),
            [byte]
        );
    }
    assert_eq!(checked, entries);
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
fn auto_detects_utf8() {
    let jp = "ゲームコンテンツを終了します。".as_bytes();
    assert_eq!(auto::detect(&[jp]).codec, Codec::Utf8);
    assert_eq!(auto::detect(&[b"SCORE=100"]).codec, Codec::Cp932);

    let bad: &[u8] = &[0x83, 0x65, 0x83, 0x58, 0x83, 0x67];
    assert_ne!(auto::detect(&[bad]).codec, Codec::Utf8);
}

fn single_byte_roundtrip(codec: Codec) {
    let high: &[u16; 0x80] = match codec {
        Codec::Cp932 => CP932_TABLE.single_high,
        Codec::Gbk => GBK_TABLE.single_high,
        Codec::Big5 => BIG5_TABLE.single_high,
        Codec::Cp949 => CP949_TABLE.single_high,
        Codec::Cp1252 => CP1252_TABLE.single_high,
        Codec::Utf8 => panic!(
            "UTF-8 has no single-byte table; this case covers single/double-byte tables only"
        ),
    };
    for b in 0x00u16..0x100 {
        let bytes = [b as u8];
        let decoded = codec.decode(&bytes, b"t");
        if b < 0x80 {
            assert_eq!(decoded.unwrap(), (b as u8 as char).to_string());
            continue;
        }
        let unit = high[usize::from(b) - 0x80];
        if unit == 0 {
            assert!(decoded.is_err(), "0x{b:02X} should be invalid");
        } else {
            let ch = char::from_u32(u32::from(unit)).unwrap();
            assert_eq!(decoded.unwrap(), ch.to_string());
            assert_eq!(codec.encode(ch.to_string().as_str(), b"t").unwrap(), bytes);
        }
    }
}

#[test]
fn single_byte_roundtrip_cp932() {
    single_byte_roundtrip(Codec::Cp932);
}

#[test]
fn single_byte_roundtrip_gbk() {
    single_byte_roundtrip(Codec::Gbk);
}

#[test]
fn single_byte_roundtrip_big5() {
    single_byte_roundtrip(Codec::Big5);
}

#[test]
fn single_byte_roundtrip_cp949() {
    single_byte_roundtrip(Codec::Cp949);
}

#[test]
fn single_byte_roundtrip_cp1252() {
    single_byte_roundtrip(Codec::Cp1252);
}
