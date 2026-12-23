#![allow(clippy::unwrap_used)]

use std::path::Path;
use std::path::PathBuf;

use yu_engine::host_paths::HostPathOverrides;
use yu_engine::host_paths::PlatformHome;
use yu_engine::host_paths::resolve_host_paths;

#[test]
fn save_path_is_normalized_with_trailing_slash() {
    let paths = resolve_host_paths(
        Path::new("proj/save"),
        &HostPathOverrides::default(),
        &PlatformHome {
            home: Some("/home/u".into()),
            documents: Some("/home/u/Documents".into()),
        },
    );
    assert_eq!(paths.save_path.as_deref(), Some(b"proj/save/".as_slice()));
    assert_eq!(paths.system_path.as_deref(), Some(b"proj/".as_slice()));
    assert_eq!(paths.appdata_path.as_deref(), Some(b"/home/u/".as_slice()));
    assert_eq!(paths.personal_path.as_deref(), Some(b"/home/u/Documents/".as_slice()));
    assert_eq!(paths.project_path, None, "manual has no page ⇒ no guessing");
}

#[test]
fn non_ascii_save_root_is_injected_as_cp932() {
    let root = Path::new("D:/games/サンプル/save");
    let paths = resolve_host_paths(root, &HostPathOverrides::default(), &PlatformHome::default());
    let bytes = paths.save_path.expect("save_path");
    let decoded = yu_format::codec::decode(&bytes, b"test").expect("injected bytes must be valid CP932");
    assert_eq!(decoded, "D:/games/サンプル/save/");

    assert_ne!(bytes, decoded.as_bytes());
}

#[test]
fn overrides_win_over_platform_defaults() {
    let overrides = HostPathOverrides {
        system_path: Some(PathBuf::from("/game")),
        appdata_path: Some(PathBuf::from("/data/app")),
        personal_path: Some(PathBuf::from("/sdcard/Documents")),
        project_path: Some(b"/game/project".to_vec()),
    };
    let paths = resolve_host_paths(
        Path::new("/data/app/save"),
        &overrides,
        &PlatformHome {
            home: Some("/home/u".into()),
            documents: Some("/home/u/Documents".into()),
        },
    );
    assert_eq!(paths.system_path.as_deref(), Some(b"/game/".as_slice()));
    assert_eq!(paths.save_path.as_deref(), Some(b"/data/app/save/".as_slice()));
    assert_eq!(paths.appdata_path.as_deref(), Some(b"/data/app/".as_slice()));
    assert_eq!(paths.personal_path.as_deref(), Some(b"/sdcard/Documents/".as_slice()));
    assert_eq!(paths.project_path.as_deref(), Some(b"/game/project".as_slice()));
}

#[test]
fn absolute_save_root_keeps_its_own_parent_as_system_path() {
    let paths = resolve_host_paths(
        Path::new("/opt/game/save"),
        &HostPathOverrides::default(),
        &PlatformHome::default(),
    );
    assert_eq!(paths.system_path.as_deref(), Some(b"/opt/game/".as_slice()));
    assert_eq!(paths.save_path.as_deref(), Some(b"/opt/game/save/".as_slice()));
    assert_eq!(paths.appdata_path, None, "no home directory means we do not invent one");
    assert_eq!(paths.personal_path, None);
}
