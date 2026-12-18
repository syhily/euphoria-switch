use yu_diag::json::*;

#[test]
fn byte_string_roundtrip() {
    let bytes = vec![0x00, 0x1f, b'"', b'\\', 0x7f, 0x80, 0xe9, 0xff];
    let mut s = String::new();
    write_bytes(&mut s, &bytes);
    let parsed = parse(&s).unwrap();
    let text = as_str(&parsed).unwrap();
    assert_eq!(bytes_from_string(text).unwrap(), bytes);
}

#[test]
fn unicode_string_roundtrip() {
    let mut s = String::new();
    write_string(&mut s, "テスト \"quoted\"\n");
    let parsed = parse(&s).unwrap();
    assert_eq!(as_str(&parsed).unwrap(), "テスト \"quoted\"\n");
}

#[test]
fn rejects_trailing_data() {
    assert!(parse("1 2").is_err());
}

#[test]
fn rejects_duplicate_keys() {
    assert!(parse(r#"{"a":1,"a":2}"#).is_err());
}
