#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;
use std::path::PathBuf;

use yu_engine::project::Project;
use yu_format::movie::mpeg::MovieCodec;
use yu_format::movie::mpeg::PROBE_BYTES;
use yu_format::movie::mpeg::probe_codec;
use yu_test_support::pack::build_pack_474;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;

fn temp_root(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("yu-project-mount-{tag}-{}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn mpeg_pack_header() -> Vec<u8> {
    vec![0x00, 0x00, 0x01, 0xba, 0x21, 0x00, 0x01, 0x00, 0x01, 0x80, 0x05, 0x7d]
}

#[test]
fn loose_sources_skip_real_archives_but_keep_disguised_media() {
    let root = temp_root("shared");
    fs::create_dir_all(root.join("pac")).unwrap();
    fs::create_dir_all(root.join("cg")).unwrap();
    fs::create_dir_all(root.join("resources/cgsys")).unwrap();
    fs::write(
        root.join("pac/nested_archive.ypf"),
        build_pack_474(&[(b"cg/packed.txt", b"packed-content")]),
    )
    .unwrap();
    fs::write(root.join("pac/op.ypf"), mpeg_pack_header()).unwrap();
    fs::write(root.join("cg/loose.txt"), b"loose-content").unwrap();
    fs::write(root.join("resources/cgsys/splash.png"), b"resource-bytes").unwrap();

    let project = Project::discover(&root, None).unwrap();
    let mount = project.mount().unwrap();

    let archive_key = LookupKey::new(b"pac/nested_archive.ypf").unwrap();
    assert!(
        !mount.exists(&archive_key),
        "real YPF archives must not be indexed by the loose directory source"
    );
    assert_eq!(
        mount.open(&LookupKey::new(b"cg/packed.txt").unwrap()).unwrap(),
        b"packed-content"
    );

    let movie_key = LookupKey::new(b"pac/OP.ypf").unwrap();
    assert!(
        mount.exists(&movie_key),
        "a non-YPF .ypf (MPEG-PS movie) must stay readable as a loose file"
    );
    let head = mount.open_prefix(&movie_key, PROBE_BYTES).unwrap();
    assert_eq!(probe_codec(&head), MovieCodec::Mpeg1);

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

#[test]
fn real_game_disguised_movies_are_visible_as_loose_files() {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../..")
        .canonicalize()
        .unwrap();
    let game = yu_test_support::game_root(&root);
    if !game.join("pac/true_end.ypf").is_file() {
        eprintln!("skipping: game/pac movies not present");
        return;
    }
    let source = Project::discover(&game, None).unwrap().open_source().unwrap();

    for name in ["op", "fake", "normal_bad", "normal_good", "special_bad", "true_end"] {
        let key = LookupKey::new(format!("pac/{name}.ypf").as_bytes()).unwrap();
        assert!(source.exists(&key), "pac/{name}.ypf must be visible as a loose file");
        let head = source.open_prefix(&key, PROBE_BYTES).unwrap();
        assert_eq!(probe_codec(&head), MovieCodec::Mpeg1, "pac/{name}.ypf");
    }

    for archive in ["bn", "cg", "cgsys", "se", "sn", "vo"] {
        let key = LookupKey::new(format!("pac/{archive}.ypf").as_bytes()).unwrap();
        assert!(
            !source.exists(&key),
            "pac/{archive}.ypf is a real archive and must stay out of the loose index"
        );
    }
}
