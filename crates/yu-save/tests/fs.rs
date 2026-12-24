#![allow(clippy::unwrap_used)]

use std::io;
use std::path::PathBuf;

use yu_save::fs::NativeSaveFs;
use yu_save::fs::SaveFs;

fn temp_root(tag: &str) -> PathBuf {
    let base = std::env::var_os("YURIS_TEST_TMP").map_or_else(
        || PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"),
        PathBuf::from,
    );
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
    assert_eq!(fs.read(&missing).unwrap_err().kind(), io::ErrorKind::NotFound);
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

#[test]
fn migrate_missing_save_files_ignores_config_only_and_never_overwrites() {
    let base = temp_root("migrate-missing-saves");
    let _ = std::fs::remove_dir_all(&base);
    let save_dir = base.join("save");
    let legacy_dir = base.join("legacy");
    std::fs::create_dir_all(&save_dir).unwrap();
    std::fs::create_dir_all(&legacy_dir).unwrap();

    std::fs::write(save_dir.join("config.sd"), b"new-config").unwrap();
    std::fs::write(legacy_dir.join("config.sd"), b"old-config").unwrap();
    std::fs::write(legacy_dir.join("save00001.sd"), b"save-1").unwrap();
    std::fs::write(legacy_dir.join("SAVE00002.SD"), b"save-2").unwrap();
    std::fs::write(legacy_dir.join("notes.txt"), b"notes").unwrap();
    std::fs::create_dir_all(legacy_dir.join("dir.sd")).unwrap();
    std::fs::write(save_dir.join("save00003.sd"), b"existing-save-3").unwrap();
    std::fs::write(legacy_dir.join("save00003.sd"), b"old-save-3").unwrap();

    let copied = yu_save::migrate_missing_save_files(&save_dir, &legacy_dir).unwrap();
    assert_eq!(copied, 2);

    assert_eq!(std::fs::read(save_dir.join("config.sd")).unwrap(), b"new-config");
    assert_eq!(std::fs::read(save_dir.join("save00001.sd")).unwrap(), b"save-1");
    assert_eq!(std::fs::read(save_dir.join("SAVE00002.SD")).unwrap(), b"save-2");
    assert_eq!(
        std::fs::read(save_dir.join("save00003.sd")).unwrap(),
        b"existing-save-3"
    );
    assert!(!save_dir.join("notes.txt").exists());
    assert!(!save_dir.join("dir.sd").exists());
    assert!(
        std::fs::read_dir(&save_dir)
            .unwrap()
            .all(|e| !e.unwrap().file_name().to_string_lossy().ends_with(".tmp"))
    );

    assert_eq!(yu_save::migrate_missing_save_files(&save_dir, &legacy_dir).unwrap(), 0);
    let absent = base.join("no-legacy");
    assert_eq!(yu_save::migrate_missing_save_files(&save_dir, &absent).unwrap(), 0);

    let _ = std::fs::remove_dir_all(&base);
}

#[test]
fn create_dir_all_is_idempotent_and_skips_commit_when_already_present() {
    let base = temp_root("fs-create-dir-idempotent");
    let _ = std::fs::remove_dir_all(&base);
    let fs = NativeSaveFs;
    fs.create_dir_all(&base).unwrap();
    assert!(fs.exists(&base));
    fs.create_dir_all(&base).unwrap();
    fs.create_dir_all(&base.join("nested")).unwrap();
    assert!(base.join("nested").is_dir());
    let _ = std::fs::remove_dir_all(&base);
}
