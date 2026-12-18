#[test]
fn standard_check_value() {
    assert_eq!(yu_model::hash::crc32(b"123456789"), 0xcbf4_3926);
    assert_eq!(yu_model::hash::crc32(b""), 0);
}

#[test]
fn table_matches_bitwise_reference() {
    fn bitwise(data: &[u8]) -> u32 {
        let mut crc = !0u32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    }
    let samples: &[&[u8]] = &[
        b"",
        b"a",
        b"abc",
        b"123456789",
        b"\x00\x01\x02\x03\xff\xfe",
        b"The quick brown fox jumps over the lazy dog",
        &[0x82u8, 0xa0, 0x82, 0xa2, 0x82, 0xa4],
    ];
    for s in samples {
        assert_eq!(yu_model::hash::crc32(s), bitwise(s), "样本 {s:?}");
    }
}
