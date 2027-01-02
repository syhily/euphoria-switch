#![allow(clippy::unwrap_used)]

use std::io::Read;

use yu_diag::Diag;
use yu_vfs::DataSource;
use yu_vfs::Entry;
use yu_vfs::dir::DirSource;
use yu_vfs::key::LookupKey;
use yu_vfs::mem::MemSource;
use yu_vfs::missing;
use yu_vfs::mount::Mount;

fn mem(files: &[(&[u8], &[u8])]) -> Box<dyn DataSource> {
    let mut source = MemSource::new();
    for (path, bytes) in files {
        source.insert(path, bytes.to_vec()).unwrap();
    }
    Box::new(source)
}

#[test]
fn later_source_overrides_earlier() {
    let mut mount = Mount::new();
    mount.push(mem(&[(b"a.txt", b"base"), (b"only_base.txt", b"b")]));
    mount.push(mem(&[(b"a.txt", b"update"), (b"only_update.txt", b"u")]));

    assert_eq!(mount.open_path(b"a.txt").unwrap(), b"update");
    assert_eq!(mount.open_path(b"only_base.txt").unwrap(), b"b");
    assert_eq!(mount.open_path(b"only_update.txt").unwrap(), b"u");
    let key = LookupKey::new(b"a.txt").unwrap();
    assert_eq!(mount.open_range(&key, 1, 3).unwrap(), b"pda");
    assert_eq!(mount.file_len(&key), Some(6));

    let root = mount.list(&LookupKey::root()).unwrap();
    let names: Vec<&[u8]> = root.iter().map(|e| e.name.as_slice()).collect();
    assert_eq!(names, vec![b"a.txt".as_slice(), b"only_base.txt", b"only_update.txt"]);

    assert_eq!(root[0].size, Some(6));
}

#[test]
fn open_prefix_uses_source_prefix_path() {
    struct PrefixSource;
    impl DataSource for PrefixSource {
        fn open(&self, _: &LookupKey) -> Result<Vec<u8>, Diag> {
            panic!("Mount::open_prefix fell back to full open")
        }

        fn open_prefix(&self, _: &LookupKey, max: usize) -> Result<Vec<u8>, Diag> {
            Ok(b"prefix"[..max].to_vec())
        }

        fn exists(&self, _: &LookupKey) -> bool {
            true
        }

        fn list(&self, path: &LookupKey) -> Result<Vec<Entry>, Diag> {
            Err(missing(path, "prefix-test"))
        }

        fn source_name(&self) -> &str {
            "prefix-test"
        }
    }

    let mut mount = Mount::new();
    mount.push(Box::new(PrefixSource));
    let key = LookupKey::new(b"asset.bin").unwrap();
    assert_eq!(mount.open_prefix(&key, 4).unwrap(), b"pref");
}

#[test]
fn missing_uses_recoverable_code() {
    let mut mount = Mount::new();
    mount.push(mem(&[(b"a.txt", b"a")]));
    let diag = mount.open_path(b"nope.txt").unwrap_err();
    assert_eq!(diag.code, yu_diag::code::vfs::MISSING);
    assert!(!mount.exists(&LookupKey::new(b"nope.txt").unwrap()));
}

#[test]
fn upper_file_shadows_lower_directory() {
    let mut mount = Mount::new();
    mount.push(mem(&[(b"a/b.txt", b"inner")]));
    mount.push(mem(&[(b"a", b"file")]));
    let a = LookupKey::new(b"a").unwrap();
    let diag = mount.list(&a).unwrap_err();
    assert_eq!(diag.code, yu_diag::code::vfs::NOT_DIR);
    assert_eq!(mount.open_path(b"a").unwrap(), b"file");
}

#[test]
fn upper_directory_shadows_lower_file() {
    let mut mount = Mount::new();
    mount.push(mem(&[(b"a", b"file")]));
    mount.push(mem(&[(b"a/b.txt", b"inner")]));
    let a = LookupKey::new(b"a").unwrap();
    let entries = mount.list(&a).unwrap();
    assert_eq!(entries.len(), 1);
    assert_eq!(entries[0].name, b"b.txt");
}

#[test]
fn open_reader_prefers_the_latest_source_that_streams() {
    let root = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-tmp")
        .join(format!("yu-vfs-mount-reader-{}", std::process::id()));
    std::fs::create_dir_all(root.join("pac")).unwrap();
    std::fs::write(root.join("pac/op.ypf"), b"\x00\x00\x01\xba\x21movie").unwrap();
    let mut mount = Mount::new();
    mount.push(mem(&[(b"pac/op.ypf", b"memory")]));
    assert!(
        mount.open_reader(&LookupKey::root()).is_none(),
        "memory sources do not stream"
    );
    mount.push(Box::new(DirSource::open(&root).unwrap()));

    let mut reader = mount
        .open_reader(&LookupKey::new(b"pac/op.ypf").unwrap())
        .expect("dir layer streams");
    let mut head = [0u8; 5];
    reader.read_exact(&mut head).unwrap();
    assert_eq!(&head, &[0x00, 0x00, 0x01, 0xba, 0x21]);
    assert!(mount.open_reader(&LookupKey::new(b"missing.ypf").unwrap()).is_none());

    std::fs::remove_dir_all(&root).ok();
}
