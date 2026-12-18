use std::fs;
use std::path::PathBuf;
use std::time::{SystemTime, UNIX_EPOCH};
use yu_vfs::codec::Codec;
use yu_vfs::dir::DirSource;
use yu_vfs::key::LookupKey;
use yu_vfs::DataSource;

fn temp_root(tag: &str) -> PathBuf {
    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
    let unique = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    let dir = base.join(format!("yu-vfs-{tag}-{}-{unique}", std::process::id()));
    fs::create_dir_all(&dir)
        .unwrap_or_else(|e| panic!("create_dir_all({}) failed: {e}", dir.display()));
    dir
}

#[test]
fn indexes_ascii_tree_and_folds_case() {
    let root = temp_root("dir");
    fs::create_dir_all(root.join("CG/Ev")).unwrap();
    fs::write(root.join("CG/Ev/A.PNG"), b"png").unwrap();
    fs::write(root.join("root.txt"), b"txt").unwrap();

    let src = DirSource::open(&root, Codec::Cp932).unwrap();
    let png = LookupKey::new(b"cg/ev/a.png", Codec::Cp932).unwrap();
    assert!(src.exists(&png));
    assert_eq!(src.open(&png).unwrap(), b"png");
    assert_eq!(src.open_prefix(&png, 2).unwrap(), b"pn");
    assert_eq!(src.open_prefix(&png, 16).unwrap(), b"png");
    assert_eq!(src.open_range(&png, 1, 1).unwrap(), b"n");
    assert_eq!(src.file_len(&png), Some(3));
    let root_list = src.list(&LookupKey::root()).unwrap();
    let names: Vec<&[u8]> = root_list.iter().map(|e| e.name.as_slice()).collect();
    assert_eq!(names, vec![b"cg".as_slice(), b"root.txt"]);
    assert_eq!(src.skipped_count(), 0);

    fs::remove_dir_all(&root).ok();
}

#[test]
fn non_ascii_names_are_folded_to_codec_bytes() {
    let root = temp_root("nonascii");
    fs::write(root.join("ascii.txt"), b"a").unwrap();

    let jp = root.join("日本語.txt");
    if fs::write(&jp, b"j").is_ok() {
        let src = DirSource::open(&root, Codec::Cp932).unwrap();
        assert!(src.exists(&LookupKey::new(b"ascii.txt", Codec::Cp932).unwrap()));

        let raw = [0x93, 0xfa, 0x96, 0x7b, 0x8c, 0xea, 0x2e, 0x74, 0x78, 0x74];
        let key = LookupKey::new(&raw, Codec::Cp932).unwrap();
        assert_eq!(src.open(&key).unwrap(), b"j");
        assert_eq!(src.skipped_count(), 0);
    }
    fs::remove_dir_all(&root).ok();
}

#[test]
fn unencodable_name_is_skipped_and_counted() {
    let root = temp_root("unencodable");
    fs::write(root.join("ascii.txt"), b"a").unwrap();

    let emoji = root.join("🙂.txt");
    if fs::write(&emoji, b"e").is_ok() {
        let src = DirSource::open(&root, Codec::Cp932).unwrap();
        assert!(src.exists(&LookupKey::new(b"ascii.txt", Codec::Cp932).unwrap()));
        assert_eq!(src.skipped_count(), 1);
        assert_eq!(src.skipped()[0].reason, "unencodable_name");
    }
    fs::remove_dir_all(&root).ok();
}

#[test]
fn gbk_codec_folds_names_and_keeps_trail_bytes() {
    let root = temp_root("gbkfold");
    let jp = root.join("日本語.txt");
    if fs::write(&jp, b"j").is_ok() {
        let src = DirSource::open(&root, Codec::Gbk).unwrap();

        let raw = [0xc8, 0xd5, 0xb1, 0xbe, 0xd5, 0x5a, 0x2e, 0x74, 0x78, 0x74];
        let key = LookupKey::new(&raw, Codec::Gbk).unwrap();
        assert_eq!(
            key.as_bytes(),
            &raw,
            "multibyte trail bytes must not be case-folded"
        );
        assert_eq!(src.open(&key).unwrap(), b"j");
        assert_eq!(src.skipped_count(), 0);
    }
    fs::remove_dir_all(&root).ok();
}
