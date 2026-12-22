#![allow(clippy::unwrap_used)]

use yu_vfs::key::LookupKey;

#[test]
fn folds_separators_and_ascii_case() {
    let key = LookupKey::new(br"CG\Ev/A.PNG").unwrap();
    assert_eq!(key.as_bytes(), b"cg/ev/a.png");
    assert_eq!(key.components().len(), 3);
}

#[test]
fn collapses_repeated_and_edge_separators() {
    let key = LookupKey::new(b"/a//b/").unwrap();
    assert_eq!(key.as_bytes(), b"a/b");
}

#[test]
fn cp932_halfwidth_kana_does_not_swallow_next_byte() {
    let key = LookupKey::new(&[0xb1, 0x41]).unwrap();
    assert_eq!(key.as_bytes(), &[0xb1, 0x61]);
}

#[test]
fn normalizes_dot_components() {
    let key = LookupKey::new(b"a/./b").unwrap();
    assert_eq!(key.as_bytes(), b"a/b");
    let key = LookupKey::new(br"a\.\b").unwrap();
    assert_eq!(key.as_bytes(), b"a/b");
}

#[test]
fn normalizes_parent_components() {
    assert_eq!(LookupKey::new(b"a/../b").unwrap().as_bytes(), b"b");
    assert_eq!(
        LookupKey::new(b"cgsys/../system/window/windowbg.png")
            .unwrap()
            .as_bytes(),
        b"system/window/windowbg.png"
    );
    assert_eq!(LookupKey::new(b"a/b/../../c").unwrap().as_bytes(), b"c");

    assert!(LookupKey::new(b"a/..").unwrap().is_root());
}

#[test]
fn rejects_parent_escape_after_normalization() {
    assert!(LookupKey::new(b"../a").is_err());
    assert!(LookupKey::new(b"a/../../b").is_err());
    assert!(LookupKey::new(b"..").is_err());
}

#[test]
fn rejects_nul() {
    assert!(LookupKey::new(b"a\0b").is_err());
}

#[test]
fn parent_and_file_name() {
    let key = LookupKey::new(b"a/b/c.bin").unwrap();
    assert_eq!(key.file_name(), Some(b"c.bin".as_slice()));
    assert_eq!(key.parent().unwrap().as_bytes(), b"a/b");
    assert_eq!(key.parent().unwrap().parent().unwrap().as_bytes(), b"a");
    assert!(key.parent().unwrap().parent().unwrap().parent().unwrap().is_root());
    assert!(LookupKey::root().parent().is_none());
}
