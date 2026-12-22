#[cfg(target_os = "horizon")]
pub mod app;
pub mod audio;
pub mod cursor_overlay;
pub mod deko3d;
#[cfg(target_os = "horizon")]
pub mod display;
pub mod gamepad;
#[cfg(target_os = "horizon")]
pub mod gpu;
#[cfg(target_os = "horizon")]
pub mod horizon;
pub mod input;
#[cfg(target_os = "horizon")]
pub mod presenter;
pub mod viewport;

pub const SWITCH_DATA_ROOT: &str = "sdmc:/switch/euphoria/game";
pub const SWITCH_ROMFS_DATA_ROOT: &str = "romfs:/game";
pub const SWITCH_SAVE_ROOT: &str = "save:/";
pub const SWITCH_LEGACY_SAVE_ROOT: &str = "sdmc:/switch/euphoria/save";
pub const SWITCH_DIAG_DIR: &str = "sdmc:/switch/euphoria";
pub const SWITCH_ERROR_FILE: &str = "sdmc:/switch/euphoria/error.txt";

pub fn report_error(error: &str) {
    eprintln!("euphoria-switch: {error}");
    let _ = std::fs::create_dir_all(SWITCH_DIAG_DIR);
    let _ = std::fs::write(SWITCH_ERROR_FILE, error);
}

pub fn host_fonts() -> Vec<std::sync::Arc<Vec<u8>>> {
    vec![
        std::sync::Arc::new(include_bytes!("../../localization/fonts/MiSans.ttf").to_vec()),
        std::sync::Arc::new(include_bytes!("../../localization/fonts/OPPOSans.ttf").to_vec()),
        std::sync::Arc::new(include_bytes!("../../localization/fonts/OPPOSerif.ttf").to_vec()),
    ]
}
