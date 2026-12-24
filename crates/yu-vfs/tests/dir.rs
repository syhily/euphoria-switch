#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;
use std::time::SystemTime;
use std::time::UNIX_EPOCH;

use yu_vfs::DataSource;
use yu_vfs::dir::DirSource;
use yu_vfs::key::LookupKey;

fn temp_root(tag: &str) -> PathBuf {
    let base = std::env::var_os("YURIS_TEST_TMP").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"),
        PathBuf::from,
    );
    let unique = SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos();
    let dir = base.join(format!("yu-vfs-{tag}-{}-{unique}", std::process::id()));
    fs::create_dir_all(&dir).unwrap_or_else(|e| panic!("create_dir_all({}) failed: {e}", dir.display()));
    dir
}

#[test]
fn indexes_ascii_tree_and_folds_case() {
    let root = temp_root("dir");
    fs::create_dir_all(root.join("CG/Ev")).unwrap();
    fs::write(root.join("CG/Ev/A.PNG"), b"png").unwrap();
    fs::write(root.join("root.txt"), b"txt").unwrap();

    let src = DirSource::open(&root).unwrap();
    let png = LookupKey::new(b"cg/ev/a.png").unwrap();
    assert!(src.exists(&png));
    assert_eq!(src.open(&png).unwrap(), b"png");
    assert_eq!(src.open_prefix(&png, 2).unwrap(), b"pn");
    assert_eq!(src.open_prefix(&png, 16).unwrap(), b"png");
    assert_eq!(src.open_range(&png, 1, 1).unwrap(), b"n");
    assert_eq!(src.file_len(&png), Some(3));
    let root_list = src.list(&LookupKey::root()).unwrap();
    let names: Vec<&[u8]> = root_list.iter().map(|e| e.name.as_slice()).collect();
    assert_eq!(names, vec![b"cg".as_slice(), b"root.txt"]);
    assert_eq!(src.skipped().len(), 0);

    fs::remove_dir_all(&root).ok();
}

#[test]
fn non_ascii_names_are_folded_to_codec_bytes() {
    let root = temp_root("nonascii");
    fs::write(root.join("ascii.txt"), b"a").unwrap();

    let jp = root.join("日本語.txt");
    if fs::write(&jp, b"j").is_ok() {
        let src = DirSource::open(&root).unwrap();
        assert!(src.exists(&LookupKey::new(b"ascii.txt").unwrap()));

        let raw = [0x93, 0xfa, 0x96, 0x7b, 0x8c, 0xea, 0x2e, 0x74, 0x78, 0x74];
        let key = LookupKey::new(&raw).unwrap();
        assert_eq!(src.open(&key).unwrap(), b"j");
        assert_eq!(src.skipped().len(), 0);
    }
    fs::remove_dir_all(&root).ok();
}

#[test]
fn open_with_filter_skips_excluded_dirs_and_archive_files() {
    let root = temp_root("dir-filter");
    fs::create_dir_all(root.join("pac")).unwrap();
    fs::create_dir_all(root.join("cg")).unwrap();
    fs::write(root.join("pac/data.ypf"), b"archive-bytes").unwrap();
    fs::write(root.join("pac/keep.dat"), b"cfg").unwrap();
    fs::write(root.join("cg/skip.ypf"), b"loose-archive").unwrap();
    fs::write(root.join("cg/ok.png"), b"png").unwrap();

    let src = DirSource::open_with_filter(&root, &|rel: &std::path::Path, _is_dir: bool| {
        rel.starts_with("pac") || rel.extension().is_some_and(|ext| ext == "ypf")
    })
    .unwrap();

    assert!(!src.exists(&LookupKey::new(b"pac/keep.dat").unwrap()));
    assert!(!src.exists(&LookupKey::new(b"pac/data.ypf").unwrap()));
    assert!(!src.exists(&LookupKey::new(b"cg/skip.ypf").unwrap()));
    assert!(src.exists(&LookupKey::new(b"cg/ok.png").unwrap()));
    let root_names: Vec<Vec<u8>> = src
        .list(&LookupKey::root())
        .unwrap()
        .into_iter()
        .map(|e| e.name)
        .collect();
    assert_eq!(root_names, vec![b"cg".to_vec()]);
    fs::remove_dir_all(&root).ok();
}
