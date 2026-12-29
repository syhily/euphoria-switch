#![allow(clippy::unwrap_used)]

use std::fs;

use euphoria_switch::host_subtitles;
use euphoria_switch::install_host_assets;
use yu_engine::project::Project;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;

#[test]
fn embedded_cg_ui_assets_and_subtitles_load_into_overlay() {
    let root = std::env::temp_dir().join(format!("yu-switch-loc-pack-{}", std::process::id()));
    let _ = fs::remove_dir_all(&root);
    fs::create_dir_all(&root).unwrap();
    yu_test_support::synthetic::write_engine_fixture(&root).unwrap();

    let project = Project::discover(&root, None).unwrap();
    install_host_assets(&project).unwrap();

    let mount = project.mount().unwrap();
    for rel in [
        "emergency/dummy1.png",
        "cgsys/splash.png",
        "cgsys/attention_01.png",
        "cg/ev/sizuru.png",
    ] {
        let key = LookupKey::new(rel.as_bytes()).unwrap();
        let bytes = mount.open(&key).unwrap();
        assert_eq!(&bytes[..8], b"\x89PNG\r\n\x1a\n", "{rel} should be an embedded PNG");
    }

    let subtitles = host_subtitles();
    assert_eq!(subtitles.len(), 7);
    let store = yu_engine::subtitles::SubtitleStore::from_files(
        subtitles
            .iter()
            .map(|(name, bytes)| (name.as_slice(), bytes.as_slice())),
    )
    .expect("embedded subtitles parse into tracks");
    assert_eq!(store.tracks.len(), 7);

    fs::remove_dir_all(&root).ok();
}
