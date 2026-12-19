use yu_format::Codec;
use yu_vm::extensions::handlers::text::normalize_text_file_path;
use yu_vm::extensions::handlers::text::text_file_lines;

#[test]
fn utf8_invalid_lead_does_not_hide_ascii_path_bytes() {
    let mut path = b"\xe3/A\xf0Z/\xe3\x81/A".to_vec();
    normalize_text_file_path(&mut path, Codec::Utf8);
    assert_eq!(path, b"\xe3\\a\xf0z\\\xe3\x81\\a");
}

#[test]
fn utf8_path_preserves_complete_multibyte_characters() {
    let mut path = "SCENARIO/é終😀/A.TXT".as_bytes().to_vec();
    normalize_text_file_path(&mut path, Codec::Utf8);
    assert_eq!(path, "scenario\\é終😀\\a.txt".as_bytes());
}

#[test]
fn big5_trail_is_not_lowercased() {
    let mut path = vec![0xa1, 0x41, b'/', b'A'];
    normalize_text_file_path(&mut path, Codec::Big5);
    assert_eq!(
        path,
        vec![0xa1, 0x41, b'\\', b'a'],
        "尾字节 0x41 不得改写;ASCII 斜杠与 A 正常处理"
    );
}

#[test]
fn lead_stepping_is_independent_of_trail_validity() {
    let mut path = vec![0xa1, 0x2f, b'/'];
    normalize_text_file_path(&mut path, Codec::Big5);
    assert_eq!(path, vec![0xa1, 0x2f, b'\\']);
}

#[test]
fn cp932_trail_bytes_are_opaque() {
    let mut path = vec![0x83, 0x5c, b'/', b'X'];
    normalize_text_file_path(&mut path, Codec::Cp932);
    assert_eq!(path, vec![0x83, 0x5c, b'\\', b'x']);
}

#[test]
fn ascii_path_matches_legacy_normalization() {
    let mut path = b"SCENARIO/Start.TXT".to_vec();
    normalize_text_file_path(&mut path, Codec::Big5);
    assert_eq!(path, b"scenario\\start.txt");
}

#[test]
fn crlf_lines_get_cr_and_two_terminators() {
    let lines = text_file_lines(b"#a\r\n#b\r\n");
    assert_eq!(
        lines,
        vec![
            b"#a\r".to_vec(),
            b"#b\r".to_vec(),
            b"\r".to_vec(),
            Vec::new(),
            Vec::new(),
        ],
        "追加 CRLF 会多出一个空行(带 CR),然后是两个终止空元素"
    );
}

#[test]
fn lf_cr_and_mixed_terminators() {
    assert_eq!(
        text_file_lines(b"a\nb"),
        vec![b"a\r".to_vec(), b"b\r".to_vec(), Vec::new(), Vec::new()]
    );
    assert_eq!(
        text_file_lines(b"a\rb"),
        vec![b"a\r".to_vec(), b"b\r".to_vec(), Vec::new(), Vec::new()]
    );
    assert_eq!(
        text_file_lines(b"a\r\nb\nc"),
        vec![
            b"a\r".to_vec(),
            b"b\r".to_vec(),
            b"c\r".to_vec(),
            Vec::new(),
            Vec::new(),
        ]
    );
}

#[test]
fn empty_file_keeps_terminator_rows() {
    assert_eq!(text_file_lines(b""), vec![b"\r".to_vec(), Vec::new(), Vec::new()]);
}
