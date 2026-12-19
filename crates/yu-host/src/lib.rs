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
pub(crate) fn host_fonts() -> [std::sync::Arc<Vec<u8>>; 3] {
    static FONTS: std::sync::OnceLock<[std::sync::Arc<Vec<u8>>; 3]> = std::sync::OnceLock::new();
    FONTS
        .get_or_init(|| {
            [
                std::sync::Arc::new(
                    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../switch/fonts/MiSans.ttf")).to_vec(),
                ),
                std::sync::Arc::new(
                    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../switch/fonts/OPPOSans.ttf")).to_vec(),
                ),
                std::sync::Arc::new(
                    include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"), "/../../switch/fonts/OPPOSerif.ttf")).to_vec(),
                ),
            ]
        })
        .clone()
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
