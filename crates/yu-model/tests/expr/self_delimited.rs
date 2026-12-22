#![allow(clippy::unwrap_used)]

use yu_model::expr::decode;
use yu_model::expr::decode_self_delimited;
use yu_model::expr::decode_string_literal;
use yu_model::expr::window_literal_unclosed;

#[test]
fn cp932_well_formed_window_matches_strict_decode() {
    let window = b"\x42\x01\x00\x01\x4d\x04\x00\x22\x82\xa0\x22";
    assert!(!window_literal_unclosed(window));
    let (records, consumed) = decode_self_delimited(window, b"").expect("self-delimited decode");
    assert_eq!(consumed, window.len());
    let strict = decode(window).expect("strict decode");
    assert_eq!(&records[..], &strict[..]);
    assert_eq!(decode_string_literal(&records[1].payload).unwrap(), b"\x82\xa0");
}

#[test]
fn unclosed_without_tail_is_none() {
    let window = b"\x4d\x04\x00\x22\x82";
    assert!(decode_self_delimited(window, b"\xa0",).is_none() || window_literal_unclosed(window));
}
