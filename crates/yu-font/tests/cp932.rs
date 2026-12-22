#![allow(clippy::unwrap_used)]

use yu_font::cp932::decode;
use yu_font::cp932::decode_char;

#[test]
fn decodes_full_and_half_width() {
    let d = decode(b"A\x82\xB1B");
    assert_eq!(d.chars, vec!['A', 'こ', 'B']);
    assert_eq!(d.invalid, 0);
    assert_eq!(decode_char(b"\x82\xB1"), Some('こ'));
    assert_eq!(decode_char(b"A"), Some('A'));
}

#[test]
fn ascii_punctuation_follows_cp932_not_shift_jis_strict() {
    assert_eq!(decode_char(&[0x5c]), Some('\\'));
    assert_eq!(decode_char(&[0x7e]), Some('~'));
}

#[test]
fn rejects_non_single_char_input() {
    assert_eq!(decode_char(b""), None);
    assert_eq!(decode_char(b"AB"), None);
}

#[test]
fn epilogue_text_decodes() {
    let bytes = [0x83, 0x47, 0x83, 0x73, 0x83, 0x8d, 0x81, 0x5b, 0x83, 0x4f, 0x81, 0x42];
    let d = decode(&bytes);
    assert_eq!(d.chars, vec!['エ', 'ピ', 'ロ', 'ー', 'グ', '。']);
    assert_eq!(d.invalid, 0);
}
