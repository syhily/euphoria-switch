#![allow(clippy::unwrap_used)]

use yu_model::cp932_text::char_count;
use yu_model::cp932_text::slice_chars;
use yu_model::cp932_text::spans;

#[test]
fn cp932_lead_bytes_are_two_byte_chars() {
    let s = vec![0x83, 0x54, 0x81, 0x5b, 0x83, 0x4e, 0x83, 0x8b];
    assert_eq!(char_count(&s), 4, "「サークル」 is 4 CP932 characters");

    assert_eq!(slice_chars(&s, 0, 4), s);

    assert_eq!(slice_chars(&s, 0, 1), vec![0x83, 0x54]);
    assert_eq!(slice_chars(&s, 1, 2), vec![0x81, 0x5b]);
}

#[test]
fn mixed_ascii_and_double_byte() {
    let s = vec![b'a', 0x83, 0x54, b'b'];
    assert_eq!(char_count(&s), 3);
    assert_eq!(slice_chars(&s, 0, 2), vec![b'a', 0x83, 0x54]);
    assert_eq!(slice_chars(&s, 1, 3), vec![0x83, 0x54, b'b']);
}

#[test]
fn truncated_trailing_lead_is_single() {
    let s = vec![b'A', 0x83];
    assert_eq!(char_count(&s), 2);
    assert_eq!(spans(&s), vec![(0, 1), (1, 2)]);
}

#[test]
fn out_of_range_slices_are_empty() {
    let s = vec![0x83, 0x54];
    assert_eq!(slice_chars(&s, 5, 9), [] as [u8; 0]);
    assert_eq!(slice_chars(&s, 2, 1), [] as [u8; 0]);
}
