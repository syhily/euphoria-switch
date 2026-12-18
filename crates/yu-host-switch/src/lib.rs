mod create;
pub use create::{
    create_engine, create_engine_at, create_engine_with_gpu, create_engine_with_gpu_and_patch,
};
mod run;
pub use run::run;

use std::path::Path;

use yu_engine::engine::{Backend, Engine, EngineOptions, FontChoice};
use yu_engine::project::Project;

pub mod audio;
pub mod audio_ring;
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

static FONT_MISANS: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../switch/assets/fonts/MiSans.ttf"
));
static FONT_OPPOSANS: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../switch/assets/fonts/OPPOSans.ttf"
));
static FONT_OPPOSERIF: &[u8] = include_bytes!(concat!(
    env!("CARGO_MANIFEST_DIR"),
    "/../../switch/assets/fonts/OPPOSerif.ttf"
));

#[cfg(target_os = "horizon")]
struct RomFs(bool);

#[cfg(target_os = "horizon")]
impl RomFs {
    fn mount() -> Self {
        unsafe extern "C" {
            fn yu_romfs_init() -> i32;
        }
        Self(unsafe { yu_romfs_init() } == 0)
    }
}

#[cfg(target_os = "horizon")]
impl Drop for RomFs {
    fn drop(&mut self) {
        if self.0 {
            unsafe extern "C" {
                fn yu_romfs_exit();
            }
            unsafe { yu_romfs_exit() };
        }
    }
}

#[cfg(target_os = "horizon")]
struct SystemSave;

#[cfg(target_os = "horizon")]
impl SystemSave {
    fn mount() -> Result<Self, String> {
        unsafe extern "C" {
            fn yu_save_mount() -> i32;
        }
        let result = unsafe { yu_save_mount() };
        if result == 0 {
            Ok(Self)
        } else {
            Err(format!(
                "failed to mount the system save data: 0x{result:08x}"
            ))
        }
    }

    fn migrate_legacy(&self) {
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
            if !entry.file_type().is_ok_and(|kind| kind.is_file())
                || path.extension().is_none_or(|ext| ext != "sd")
            {
                continue;
            }
            let destination = Path::new(SWITCH_SAVE_ROOT).join(entry.file_name());
            copied |= std::fs::copy(path, destination).is_ok();
        }
        if copied {
            unsafe extern "C" {
                fn yu_save_commit() -> i32;
            }
            let _ = unsafe { yu_save_commit() };
        }
    }
}

#[cfg(target_os = "horizon")]
impl Drop for SystemSave {
    fn drop(&mut self) {
        unsafe extern "C" {
            fn yu_save_unmount();
        }
        unsafe { yu_save_unmount() };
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
