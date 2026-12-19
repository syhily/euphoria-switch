pub mod audio;
mod create;
pub mod cursor;
pub mod emergency;
pub mod gpu;
pub mod input;
mod run;
pub mod sdl;
pub mod viewport;

pub use create::create_engine;
pub use create::create_engine_at;
pub use create::create_engine_with_gpu;
pub use create::create_engine_with_gpu_and_patch;
pub use emergency::enable_emergency_escape;
pub use run::run;

pub const SWITCH_DATA_ROOT: &str = "sdmc:/switch/euphoria/game";
pub const SWITCH_ROMFS_DATA_ROOT: &str = "romfs:/game";
pub const SWITCH_SAVE_ROOT: &str = "save:/";

pub(crate) fn host_fonts() -> Vec<std::sync::Arc<Vec<u8>>> {
    const FONT_NAMES: [&str; 3] = ["MiSans.ttf", "OPPOSans.ttf", "OPPOSerif.ttf"];
    const ROOTS: [&str; 3] = ["romfs:/fonts", "sdmc:/switch/euphoria/fonts", "switch/fonts"];
    let mut fonts = Vec::new();
    for name in FONT_NAMES {
        let found = ROOTS
            .iter()
            .map(|root| std::path::Path::new(root).join(name))
            .find(|path| path.is_file())
            .and_then(|path| std::fs::read(path).ok());
        if let Some(bytes) = found {
            fonts.push(std::sync::Arc::new(bytes));
        }
    }
    fonts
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
