mod create;
pub use create::create_engine;
pub use create::create_engine_at;
pub use create::create_engine_with_gpu;
pub use create::create_engine_with_gpu_and_patch;
mod run;
use std::path::Path;

pub use run::run;
use yu_engine::engine::Backend;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::project::Project;
#[cfg(target_os = "horizon")]
use yu_platform::horizon::SystemSave;

pub mod audio;
pub mod cursor;
pub mod emergency;
pub mod gpu;
pub mod input;
pub mod sdl;
pub mod viewport;

pub use emergency::enable_emergency_escape;

pub const SWITCH_DATA_ROOT: &str = "sdmc:/switch/euphoria/game";
pub const SWITCH_ROMFS_DATA_ROOT: &str = "romfs:/game";
pub const SWITCH_SAVE_ROOT: &str = "save:/";
#[cfg(target_os = "horizon")]
const SWITCH_LEGACY_SAVE_ROOT: &str = "sdmc:/switch/euphoria/save";

static FONT_MISANS: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../switch/fonts/MiSans.ttf"));
static FONT_OPPOSANS: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../switch/fonts/OPPOSans.ttf"));
static FONT_OPPOSERIF: &[u8] = include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../switch/fonts/OPPOSerif.ttf"));

#[cfg(target_os = "horizon")]
fn migrate_legacy_saves(save: &SystemSave) {
    let system_has_saves = std::fs::read_dir(SWITCH_SAVE_ROOT)
        .map(|entries| {
            entries
                .flatten()
                .any(|entry| entry.path().extension().is_some_and(|ext| ext == "sd"))
        })
        .unwrap_or(false);
    if system_has_saves {
        return;
    }
    let Ok(entries) = std::fs::read_dir(SWITCH_LEGACY_SAVE_ROOT) else {
        return;
    };
    let mut copied = false;
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) || path.extension().is_none_or(|ext| ext != "sd") {
            continue;
        }
        let destination = Path::new(SWITCH_SAVE_ROOT).join(entry.file_name());
        copied |= std::fs::copy(path, destination).is_ok();
    }
    if copied {
        let _ = save.commit();
    }
}

#[cfg(target_os = "horizon")]
pub fn report_error(error: &str) {
    eprintln!("euphoria-switch: {error}");
    let _ = std::fs::create_dir_all("sdmc:/switch/euphoria");
    let _ = std::fs::write("sdmc:/switch/euphoria/error.txt", error);
}

#[cfg(not(target_os = "horizon"))]
pub fn report_error(error: &str) {
    eprintln!("euphoria-switch: {error}");
}
