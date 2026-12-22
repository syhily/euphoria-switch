#![allow(clippy::unwrap_used)]

use yu_format::key::DEFAULT_KEY_BYTES;
use yu_format::key::DEFAULT_KEY_U32;
use yu_format::key::crc32;
use yu_format::key::xor_segment;

#[test]
fn default_key_is_crc32_of_yu_ris() {
    assert_eq!(crc32(b"Yu-ris"), 0xd36f_ac96);

    assert_eq!(DEFAULT_KEY_U32.to_le_bytes(), [0xd3, 0x6f, 0xac, 0x96]);
    assert_eq!(DEFAULT_KEY_BYTES, [0xd3, 0x6f, 0xac, 0x96]);

    assert_eq!(DEFAULT_KEY_U32.swap_bytes(), crc32(b"Yu-ris"));
}

#[test]
fn xor_is_involutive_and_restarts_per_segment() {
    let key = DEFAULT_KEY_BYTES;
    let mut a = [0x00u8, 0x01, 0x02, 0x03, 0x04, 0x05];
    let orig = a;
    xor_segment(&mut a, &key);
    assert_ne!(a, orig);
    xor_segment(&mut a, &key);
    assert_eq!(a, orig);

    let mut one = [0xff];
    xor_segment(&mut one, &key);
    assert_eq!(one[0], 0xff ^ key[0]);
}

#[test]
fn crc32_standard_vector_and_bitwise_reference() {
    assert_eq!(crc32(b"123456789"), 0xcbf4_3926);
    assert_eq!(crc32(b""), 0);
    let bitwise = |data: &[u8]| -> u32 {
        let mut crc = !0u32;
        for &b in data {
            crc ^= u32::from(b);
            for _ in 0..8 {
                let mask = (crc & 1).wrapping_neg();
                crc = (crc >> 1) ^ (0xedb8_8320 & mask);
            }
        }
        !crc
    };
    for sample in [
        &b""[..],
        b"a",
        b"abc",
        b"123456789",
        b"\x00\x01\x02\x03\xff\xfe",
        b"The quick brown fox jumps over the lazy dog",
        b"\x82\xa0\x82\xa2\x82\xa4",
    ] {
        assert_eq!(crc32(sample), bitwise(sample));
    }
}
