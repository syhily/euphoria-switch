use yu_vfs::codec::Codec;
use yu_vfs::key::LookupKey;

#[test]
fn folds_separators_and_ascii_case() {
    let key = LookupKey::new(br"CG\Ev/A.PNG", Codec::Cp932).unwrap();
    assert_eq!(key.as_bytes(), b"cg/ev/a.png");
    assert_eq!(key.components().len(), 3);
}

#[test]
fn collapses_repeated_and_edge_separators() {
    let key = LookupKey::new(b"/a//b/", Codec::Cp932).unwrap();
    assert_eq!(key.as_bytes(), b"a/b");
}

#[test]
fn empty_path_is_root() {
    assert!(LookupKey::new(b"", Codec::Cp932).unwrap().is_root());
    assert!(LookupKey::new(b"///", Codec::Cp932).unwrap().is_root());
}

#[test]
fn byte_wise_separator_unification_matches_across_slash_styles() {
    let entry = LookupKey::new(&[0x83, 0x5c, 0x41], Codec::Cp932).unwrap();
    let query = LookupKey::new(&[0x83, 0x2f, 0x41], Codec::Cp932).unwrap();
    assert_eq!(entry.as_bytes(), query.as_bytes());
    assert_eq!(entry.as_bytes(), &[0x83, b'/', b'a']);
    assert_eq!(entry.components().len(), 2);
}

#[test]
fn gbk_pack_name_with_forward_slashes_matches_backslash_entry() {
    let font = [0xb8u8, 0xfc, 0xc9, 0xb4, 0xba, 0xda, 0xcc, 0xe5];
    let mut entry = b"cgsysf\\".to_vec();
    entry.extend_from_slice(&font);
    entry.extend_from_slice(b"\\38\\fnt_s38_n18.webp");
    let mut query = b"cgsysf/".to_vec();
    query.extend_from_slice(&font);
    query.extend_from_slice(b"/38/fnt_s38_n18.webp");
    let entry = LookupKey::new(&entry, Codec::Cp932).unwrap();
    let query_key = LookupKey::new(&query, Codec::Cp932).unwrap();
    assert_eq!(entry.as_bytes(), query_key.as_bytes());

    let gbk = LookupKey::new(&query, Codec::Gbk).unwrap();
    assert_eq!(entry.as_bytes(), gbk.as_bytes());
}

#[test]
fn cp932_halfwidth_kana_does_not_swallow_next_byte() {
    let key = LookupKey::new(&[0xb1, 0x41], Codec::Cp932).unwrap();
    assert_eq!(key.as_bytes(), &[0xb1, 0x61]);
}

#[test]
fn normalizes_dot_components() {
    let key = LookupKey::new(b"a/./b", Codec::Cp932).unwrap();
    assert_eq!(key.as_bytes(), b"a/b");
    let key = LookupKey::new(br"a\.\b", Codec::Cp932).unwrap();
    assert_eq!(key.as_bytes(), b"a/b");
}

#[test]
fn normalizes_parent_components() {
    assert_eq!(
        LookupKey::new(b"a/../b", Codec::Cp932).unwrap().as_bytes(),
        b"b"
    );
    assert_eq!(
        LookupKey::new(b"cgsys/../system/window/windowbg.png", Codec::Cp932)
            .unwrap()
            .as_bytes(),
        b"system/window/windowbg.png"
    );
    assert_eq!(
        LookupKey::new(b"a/b/../../c", Codec::Cp932)
            .unwrap()
            .as_bytes(),
        b"c"
    );

    assert!(LookupKey::new(b"a/..", Codec::Cp932).unwrap().is_root());
}

#[test]
fn rejects_parent_escape_after_normalization() {
    assert!(LookupKey::new(b"../a", Codec::Cp932).is_err());
    assert!(LookupKey::new(b"a/../../b", Codec::Cp932).is_err());
    assert!(LookupKey::new(b"..", Codec::Cp932).is_err());
}

#[test]
fn rejects_nul() {
    assert!(LookupKey::new(b"a\0b", Codec::Cp932).is_err());
}

#[test]
fn parent_and_file_name() {
    let key = LookupKey::new(b"a/b/c.bin", Codec::Cp932).unwrap();
    assert_eq!(key.file_name(), Some(b"c.bin".as_slice()));
    assert_eq!(key.parent().unwrap().as_bytes(), b"a/b");
    assert_eq!(key.parent().unwrap().parent().unwrap().as_bytes(), b"a");
    assert!(key
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .parent()
        .unwrap()
        .is_root());
    assert!(LookupKey::root().parent().is_none());
}
