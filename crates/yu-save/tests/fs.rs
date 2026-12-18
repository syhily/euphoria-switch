use std::io;
use std::path::PathBuf;
use yu_save::fs::{NativeSaveFs, SaveFs};

fn temp_root(tag: &str) -> PathBuf {
    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(PathBuf::from)
        .unwrap_or_else(|| PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
    base.join(tag)
}

#[test]
fn native_lists_sorted_and_reports_dirs() {
    let root = temp_root("fs-port");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("sub")).unwrap();
    std::fs::write(root.join("b.sd"), b"bb").unwrap();
    std::fs::write(root.join("a.sd"), b"a").unwrap();

    let fs = NativeSaveFs;
    let entries = fs.list(&root).unwrap();
    let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
    assert_eq!(names, vec!["a.sd", "b.sd", "sub"]);
    assert_eq!(entries[0].size, 1);
    assert!(entries[2].is_dir);
    assert_eq!(fs.read(&root.join("a.sd")).unwrap(), b"a");

    let _ = std::fs::remove_dir_all(&root);
}

#[test]
fn native_missing_is_not_found() {
    let fs = NativeSaveFs;
    let missing = temp_root("fs-port-missing").join("x.sd");
    assert_eq!(
        fs.read(&missing).unwrap_err().kind(),
        io::ErrorKind::NotFound
    );
    assert!(!fs.exists(&missing));
    assert!(fs.canonicalize(&missing).is_none());
}

#[test]
fn read_prefix_reads_only_the_head() {
    let root = temp_root("fs-port-prefix");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).unwrap();
    let path = root.join("head.sd");
    std::fs::write(&path, b"YSSD\x03\x00\x00\x00payload").unwrap();

    let fs = NativeSaveFs;
    assert_eq!(fs.read_prefix(&path, 8).unwrap(), b"YSSD\x03\x00\x00\x00");

    assert_eq!(fs.read_prefix(&path, 4096).unwrap().len(), 15);

    let _ = std::fs::remove_dir_all(&root);
}
