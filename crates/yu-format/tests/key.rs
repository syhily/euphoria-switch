use yu_format::key::*;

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
