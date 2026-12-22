#![allow(clippy::unwrap_used)]

use yu_diag::code;
use yu_format::Codec;
use yu_vfs::DataSource;
use yu_vfs::key::LookupKey;
use yu_vfs::mem::MemSource;

#[test]
fn insert_and_read_with_case_folding() {
    let mut src = MemSource::new(Codec::Cp932);
    src.insert(br"CG\Ev\A.PNG", vec![1, 2, 3]).unwrap();
    let key = LookupKey::new(b"cg/ev/a.png", Codec::Cp932).unwrap();
    assert_eq!(src.open(&key).unwrap(), vec![1, 2, 3]);
    assert_eq!(src.open_prefix(&key, 2).unwrap(), vec![1, 2]);
    assert_eq!(src.open_range(&key, 1, 2).unwrap(), vec![2, 3]);
    assert_eq!(src.file_len(&key), Some(3));
    assert!(src.exists(&key));
    let root = src.list(&LookupKey::root()).unwrap();
    assert_eq!(root.len(), 1);
    assert_eq!(root[0].name, b"cg");
}

#[test]
fn missing_entry_is_recoverable() {
    let src = MemSource::new(Codec::Cp932);
    let key = LookupKey::new(b"nope", Codec::Cp932).unwrap();
    let diag = src.open(&key).unwrap_err();
    assert_eq!(diag.code, code::vfs::MISSING);
    assert!(!src.exists(&key));
}

#[test]
fn explicit_empty_dir_is_listable() {
    let mut src = MemSource::new(Codec::Cp932);
    src.insert_dir(b"empty").unwrap();
    let key = LookupKey::new(b"empty", Codec::Cp932).unwrap();
    assert_eq!(src.list(&key).unwrap(), [] as [yu_vfs::Entry; 0]);
}
