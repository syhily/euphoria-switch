#![allow(clippy::unwrap_used)]

use std::ffi::OsString;
use std::fs;
use std::path::PathBuf;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use euphoria_linux::paths::CliAction;
use euphoria_linux::paths::LaunchOptions;
use euphoria_linux::paths::data_candidates;
use euphoria_linux::paths::is_game_data_dir;
use euphoria_linux::paths::normalize_game_dir;
use euphoria_linux::paths::parse_launch_args;
use euphoria_linux::paths::remember_game_data_dir;
use euphoria_linux::paths::resolve_picked_game_dir;
use euphoria_linux::paths::saved_game_data_dir;
use euphoria_linux::paths::support_dir_from;
use euphoria_linux::paths::xdg_data_home_from;

static SEQ: AtomicU64 = AtomicU64::new(0);

fn temp_dir(label: &str) -> PathBuf {
    let n = SEQ.fetch_add(1, Ordering::Relaxed);
    let dir = std::env::temp_dir().join(format!("euphoria-linux-test-{}-{label}-{n}", std::process::id()));
    let _ = fs::remove_dir_all(&dir);
    fs::create_dir_all(&dir).unwrap();
    dir
}

fn make_game_dir(dir: &std::path::Path) {
    fs::create_dir_all(dir.join("pac")).unwrap();
    fs::write(dir.join("pac").join("bn.ypf"), b"YPF0").unwrap();
}

#[test]
fn xdg_data_home_prefers_absolute_and_ignores_relative() {
    let home = PathBuf::from("/home/alice");
    assert_eq!(
        xdg_data_home_from(Some(&home), Some(OsString::from("/data/xdg")).as_deref()),
        PathBuf::from("/data/xdg")
    );
    assert_eq!(
        xdg_data_home_from(Some(&home), Some(OsString::from("relative/xdg")).as_deref()),
        PathBuf::from("/home/alice/.local/share")
    );
    assert_eq!(
        xdg_data_home_from(Some(&home), Some(OsString::new()).as_deref()),
        PathBuf::from("/home/alice/.local/share")
    );
}

#[test]
fn support_dir_uses_xdg_and_override() {
    let home = PathBuf::from("/home/alice");
    assert_eq!(
        support_dir_from(Some(&home), Some(OsString::from("/xdg")).as_deref(), None),
        PathBuf::from("/xdg/euphoria")
    );
    assert_eq!(
        support_dir_from(
            Some(&home),
            Some(OsString::from("/xdg")).as_deref(),
            Some(OsString::from("/custom/support")).as_deref(),
        ),
        PathBuf::from("/custom/support")
    );
    assert_eq!(
        support_dir_from(Some(&home), None, Some(OsString::new()).as_deref()),
        PathBuf::from("/home/alice/.local/share/euphoria")
    );
}

#[test]
fn game_dir_normalization_and_remember_roundtrip() {
    let root = temp_dir("normalize");
    let game = root.join("game");
    make_game_dir(&game);

    assert!(is_game_data_dir(&game));
    assert!(!is_game_data_dir(&root));
    assert_eq!(normalize_game_dir(&root), game);
    assert_eq!(normalize_game_dir(&game.join("pac")), game);
    assert_eq!(resolve_picked_game_dir(&game.join("pac")), Some(game.clone()));
    assert_eq!(resolve_picked_game_dir(&root.join("missing")), None);

    let support = root.join("support");
    assert_eq!(saved_game_data_dir(&support), None);
    remember_game_data_dir(&support, &game).unwrap();
    assert_eq!(saved_game_data_dir(&support).as_deref(), Some(game.as_path()));
    fs::write(support.join("game_dir.txt"), "   \n").unwrap();
    assert_eq!(saved_game_data_dir(&support), None);

    let _ = fs::remove_dir_all(&root);
}

#[test]
fn candidates_prioritize_explicit_then_env_then_saved_then_local() {
    let launch = LaunchOptions {
        data_dir: Some(PathBuf::from("/explicit")),
        save_dir: None,
        resources_dir: Some(PathBuf::from("/res")),
    };
    let support = PathBuf::from("/support");
    let exe = PathBuf::from("/opt/euphoria");
    let cwd = PathBuf::from("/cwd");
    let saved = PathBuf::from("/saved-game");
    let env_dir = OsString::from("/env-game");
    let candidates = data_candidates(
        &launch,
        &support,
        launch.resources_dir.as_deref(),
        Some(&env_dir),
        Some(&exe),
        Some(&cwd),
        Some(&saved),
    );
    assert_eq!(
        candidates,
        vec![
            PathBuf::from("/explicit"),
            PathBuf::from("/env-game"),
            PathBuf::from("/res/game"),
            PathBuf::from("/opt/euphoria/game"),
            PathBuf::from("/saved-game"),
            PathBuf::from("/support/game"),
            PathBuf::from("/cwd/game"),
        ]
    );
}

#[test]
fn parse_launch_args_handles_flags_and_help() {
    let args = vec![
        OsString::from("--data"),
        OsString::from("/game"),
        OsString::from("--save"),
        OsString::from("/save"),
        OsString::from("--resources"),
        OsString::from("/res"),
    ];
    assert_eq!(
        parse_launch_args(args).unwrap(),
        CliAction::Run(LaunchOptions {
            data_dir: Some(PathBuf::from("/game")),
            save_dir: Some(PathBuf::from("/save")),
            resources_dir: Some(PathBuf::from("/res")),
        })
    );
    assert_eq!(parse_launch_args([OsString::from("--help")]).unwrap(), CliAction::Help);
    assert_eq!(parse_launch_args([OsString::from("-h")]).unwrap(), CliAction::Help);
    assert!(parse_launch_args([OsString::from("--data")]).is_err());
    assert!(parse_launch_args([OsString::from("--unknown")]).is_err());
}

#[test]
fn write_spv_cache_writes_flat_safe_names() {
    let tmp = std::env::temp_dir().join(format!("euphoria-spv-cache-test-{}", std::process::id()));
    let _ = fs::remove_dir_all(&tmp);
    let files = vec![
        ("a.spv".to_string(), vec![1, 2, 3, 4]),
        ("../escape.spv".to_string(), vec![9, 9, 9, 9]),
    ];
    let out = euphoria_linux::paths::write_spv_cache(&tmp, &files).unwrap();
    assert_eq!(fs::read(out.join("a.spv")).unwrap(), vec![1, 2, 3, 4]);
    assert!(!tmp.parent().unwrap().join("escape.spv").exists());
    let _ = fs::remove_dir_all(&tmp);
}
