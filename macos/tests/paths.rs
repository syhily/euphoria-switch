#![allow(clippy::unwrap_used)]

use std::fs;
use std::path::Path;

use euphoria_macos::paths::HostDirs;
use euphoria_macos::paths::LaunchOptions;
use euphoria_macos::paths::is_game_data_dir;
use euphoria_macos::paths::normalize_game_dir;
use euphoria_macos::paths::remember_game_data_dir;
use euphoria_macos::paths::resolve_picked_game_dir;
use euphoria_macos::paths::saved_game_data_dir;

fn temp_base(tag: &str) -> std::path::PathBuf {
    let nanos = std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_nanos();
    std::env::temp_dir().join(format!("euphoria-macos-paths-{tag}-{}-{nanos}", std::process::id()))
}

fn make_packed_game(dir: &Path) {
    fs::create_dir_all(dir.join("pac")).unwrap();
    fs::write(dir.join("pac/bn.ypf"), b"YPF\0").unwrap();
}

#[test]
fn loose_and_packed_data_dirs_are_recognized() {
    let base = temp_base("detect");
    let _ = fs::remove_dir_all(&base);
    let packed = base.join("packed");
    make_packed_game(&packed);
    assert!(is_game_data_dir(&packed));

    let loose = base.join("loose");
    fs::create_dir_all(loose.join("ysbin")).unwrap();
    assert!(is_game_data_dir(&loose));
    assert!(!is_game_data_dir(&base.join("missing")));

    fs::remove_dir_all(&base).unwrap();
}

#[test]
fn normalize_and_resolve_accept_game_root_pac_or_parent_folder() {
    let base = temp_base("normalize");
    let game = base.join("game");
    make_packed_game(&game);

    assert_eq!(normalize_game_dir(&game), game);
    assert_eq!(normalize_game_dir(&game.join("pac")), game);
    assert_eq!(normalize_game_dir(&base), game);
    assert_eq!(
        resolve_picked_game_dir(&game.join("pac")).as_deref(),
        Some(game.as_path())
    );
    assert_eq!(resolve_picked_game_dir(&base).as_deref(), Some(game.as_path()));
    assert!(resolve_picked_game_dir(&base.join("empty")).is_none());

    fs::remove_dir_all(&base).unwrap();
}

#[test]
fn remembered_game_dir_roundtrips_and_resolves_before_fallbacks() {
    let base = temp_base("remember");
    let support = base.join("support");
    let game = base.join("original-game");
    make_packed_game(&game);

    assert!(saved_game_data_dir(&support).is_none());
    remember_game_data_dir(&support, &game).unwrap();
    assert_eq!(saved_game_data_dir(&support).as_deref(), Some(game.as_path()));

    let explicit = LaunchOptions {
        data_dir: Some(game.join("pac")),
        resources_dir: Some(base.join("empty-resources")),
        ..LaunchOptions::default()
    };
    let resolved = HostDirs::resolve(&explicit).unwrap();
    assert_eq!(resolved.data_root, game);

    fs::remove_dir_all(&base).unwrap();
}
