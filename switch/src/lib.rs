#[cfg(target_os = "horizon")]
pub mod app;
pub mod app_flow;
pub mod audio;
pub mod cursor_baked;
pub mod cursor_overlay;
pub mod deko3d;
pub mod dialogs;
#[cfg(target_os = "horizon")]
pub mod display;
pub mod display_flow;
pub mod gamepad;
#[cfg(target_os = "horizon")]
pub mod gpu;
pub mod horizon;
pub mod input;
pub mod logger;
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
    log::error!("{error}");
    let _ = std::fs::create_dir_all(SWITCH_DIAG_DIR);
    let _ = std::fs::write(SWITCH_ERROR_FILE, error);
}

pub const fn exception_kind_label(error_desc: u32) -> &'static str {
    match error_desc {
        0x100 => "instruction_abort",
        0x101 => "other",
        0x102 => "misaligned_pc",
        0x103 => "misaligned_sp",
        0x104 => "trap",
        0x106 => "serror",
        0x301 => "bad_svc",
        _ => "unknown",
    }
}

pub fn host_fonts() -> Vec<std::sync::Arc<Vec<u8>>> {
    vec![
        std::sync::Arc::new(include_bytes!("../../localization/fonts/OPPOSans.ttf").to_vec()),
        std::sync::Arc::new(include_bytes!("../../localization/fonts/MiSans.ttf").to_vec()),
        std::sync::Arc::new(include_bytes!("../../localization/fonts/OPPOSerif.ttf").to_vec()),
    ]
}

pub fn yusub_bytes() -> Option<Vec<u8>> {
    mod embedded {
        include!(concat!(env!("OUT_DIR"), "/yusub.rs"));
    }
    if embedded::YUSUB_BYTES.is_empty() {
        None
    } else {
        Some(embedded::YUSUB_BYTES.to_vec())
    }
}
