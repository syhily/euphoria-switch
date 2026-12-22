#![allow(clippy::unwrap_used)]

#[test]
fn cp932_lookup_key_steps() {
    let bytes = [0x82, 0xa0, b'/', b'a'];
    assert_eq!(yu_format::codec::char_len_at(&bytes, 0), 2);
    assert_eq!(yu_format::codec::char_len_at(&bytes, 1), 1);
    assert_eq!(yu_format::codec::char_len_at(&bytes, 2), 1);
}
