#![allow(clippy::unwrap_used)]

use yu_format::Codec;

#[test]
fn cp932_lookup_key_steps() {
    let bytes = [0x82, 0xa0, b'/', b'a'];
    assert_eq!(Codec.char_len_at(&bytes, 0), 2);
    assert_eq!(Codec.char_len_at(&bytes, 1), 1);
    assert_eq!(Codec.char_len_at(&bytes, 2), 1);
}
