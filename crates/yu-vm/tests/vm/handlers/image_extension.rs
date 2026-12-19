use yu_vm::vm::handlers::media_info::resolve::has_image_extension;

#[test]
fn cp932_trail_backslash_is_not_a_path_separator() {
    assert!(has_image_extension(b"cg/\x83\x5c.png"));
    assert!(has_image_extension(b"cg\\\x83\x5c.png"));
    assert!(!has_image_extension(b"cg/\x83\x5c"));
}

#[test]
fn leading_dot_is_not_an_extension() {
    assert!(!has_image_extension(b"cg/.hidden"));
    assert!(has_image_extension(b"cg/a.png"));
    assert!(!has_image_extension(b"cg/a"));
}

#[test]
fn trail_backslash_never_splits_last_component() {
    for lead in (0x81u8..=0x9f).chain(0xe0..=0xfc) {
        let mut key = b"cg/".to_vec();
        key.push(lead);
        key.push(0x5c);
        assert!(!has_image_extension(&key), "lead={lead:#04x}");
        key.extend_from_slice(b".png");
        assert!(has_image_extension(&key), "lead={lead:#04x}");
    }
}
