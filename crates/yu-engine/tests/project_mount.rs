#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::PathBuf;

use yu_engine::project::Project;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;

fn temp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("yu-project-mount-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

#[test]
fn mount_excludes_archive_files_from_loose_sources_and_reuses_mount() {
    let root = temp_root("shared");
    fs::create_dir_all(root.join("pac")).unwrap();
    fs::create_dir_all(root.join("cg")).unwrap();
    fs::create_dir_all(root.join("resources/cgsys")).unwrap();
    fs::write(root.join("cg/nested_archive.ypf"), b"fake-archive-body").unwrap();
    fs::write(root.join("cg/loose.txt"), b"loose-content").unwrap();
    fs::write(root.join("resources/cgsys/splash.png"), b"resource-bytes").unwrap();

    let project = Project::discover(&root, None).unwrap();
    let mount = project.mount().unwrap();

    let ypf_key = LookupKey::new(b"cg/nested_archive.ypf").unwrap();
    assert!(
        !mount.exists(&ypf_key),
        "archive files themselves must not be indexed by the loose directory source"
    );

    let loose_key = LookupKey::new(b"cg/loose.txt").unwrap();
    assert_eq!(mount.open(&loose_key).unwrap(), b"loose-content");
    let splash_key = LookupKey::new(b"cgsys/splash.png").unwrap();
    assert_eq!(mount.open(&splash_key).unwrap(), b"resource-bytes");

    fs::write(root.join("cg/added_later.txt"), b"after-first-mount").unwrap();
    let reopened = project.open_source().unwrap();
    assert!(
        !reopened.exists(&LookupKey::new(b"cg/added_later.txt").unwrap()),
        "dir sources are cached and not re-walked on every open_source call"
    );

    fs::remove_dir_all(&root).ok();
}

#[test]
fn open_source_returns_shared_mount_without_rewalking() {
    let root = temp_root("noscan");
    fs::create_dir_all(root.join("cg")).unwrap();
    fs::write(root.join("cg/a.txt"), b"1").unwrap();

    let project = Project::discover(&root, None).unwrap();
    let first = project.open_source().unwrap();
    let second = project.open_source().unwrap();
    assert!(first.exists(&LookupKey::new(b"cg/a.txt").unwrap()));
    assert!(second.exists(&LookupKey::new(b"cg/a.txt").unwrap()));
    fs::remove_dir_all(&root).ok();
}
