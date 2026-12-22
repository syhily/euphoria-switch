#![allow(clippy::unwrap_used)]

use yu_diag::code;
use yu_format::Codec;
use yu_vfs::DirTree;
use yu_vfs::LookupKey;

#[test]
fn dir_tree_lists_children_in_insertion_order() {
    let mut tree = DirTree::new();
    let b = LookupKey::new(b"b.txt", Codec::Cp932).unwrap();
    let a = LookupKey::new(b"a.txt", Codec::Cp932).unwrap();
    let sub = LookupKey::new(b"sub/c.bin", Codec::Cp932).unwrap();
    tree.insert_file(&b, 2).unwrap();
    tree.insert_file(&a, 1).unwrap();
    tree.insert_file(&sub, 3).unwrap();
    let root = tree.list(&LookupKey::root(), "test").unwrap();
    let names: Vec<&[u8]> = root.iter().map(|e| e.name.as_slice()).collect();
    assert_eq!(names, vec![b"b.txt".as_slice(), b"a.txt", b"sub"]);

    tree.insert_file(&b, 9).unwrap();
    let root = tree.list(&LookupKey::root(), "test").unwrap();
    let names: Vec<&[u8]> = root.iter().map(|e| e.name.as_slice()).collect();
    assert_eq!(names, vec![b"b.txt".as_slice(), b"a.txt", b"sub"]);
    assert_eq!(root[0].size, Some(9));
    let inner = tree
        .list(&LookupKey::new(b"sub", Codec::Cp932).unwrap(), "test")
        .unwrap();
    assert_eq!(inner.len(), 1);
    assert_eq!(inner[0].size, Some(3));
}

#[test]
fn dir_tree_reports_file_and_missing() {
    let mut tree = DirTree::new();
    let a = LookupKey::new(b"a.txt", Codec::Cp932).unwrap();
    tree.insert_file(&a, 1).unwrap();
    assert_eq!(tree.list(&a, "test").unwrap_err().code, code::vfs::NOT_DIR);
    let missing_key = LookupKey::new(b"nope", Codec::Cp932).unwrap();
    assert_eq!(tree.list(&missing_key, "test").unwrap_err().code, code::vfs::MISSING);
}

#[test]
fn dir_tree_rejects_file_dir_collision() {
    let mut tree = DirTree::new();
    let a = LookupKey::new(b"a", Codec::Cp932).unwrap();
    let ab = LookupKey::new(b"a/b", Codec::Cp932).unwrap();
    tree.insert_file(&a, 1).unwrap();
    assert_eq!(tree.insert_file(&ab, 2).unwrap_err().code, code::vfs::PATH_COLLISION);
}
