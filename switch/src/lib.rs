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
pub mod dk_present;
pub mod gamepad;
pub mod horizon;
pub mod input;
pub mod logger;
pub mod pointer;
pub mod scene;
pub mod viewport;

pub const SWITCH_DATA_ROOT: &str = "sdmc:/switch/euphoria/game";
pub const SWITCH_ROMFS_DATA_ROOT: &str = "romfs:/game";
pub const SWITCH_SAVE_ROOT: &str = "save:/";
pub const SWITCH_LEGACY_SAVE_ROOT: &str = "sdmc:/switch/euphoria/save";
pub const SWITCH_DIAG_DIR: &str = "sdmc:/switch/euphoria";
pub const SWITCH_ERROR_FILE: &str = "sdmc:/switch/euphoria/error.txt";

pub fn report_error(error: &str) {
    if logger::debug_logging_enabled() {
        eprintln!("euphoria-switch: {error}");
        log::error!("{error}");
    }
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

fn host_fonts_cached() -> &'static Vec<std::sync::Arc<Vec<u8>>> {
    static FONTS: std::sync::OnceLock<Vec<std::sync::Arc<Vec<u8>>>> = std::sync::OnceLock::new();
    FONTS.get_or_init(|| {
        mod embedded {
            include!(concat!(env!("OUT_DIR"), "/font_z_meta.rs"));
        }
        let compressed = [embedded::MISANS_Z];
        compressed
            .into_iter()
            .map(|z| {
                let bytes = yu_host::create::decompress_z(z).expect("embedded host font zlib decompress");
                std::sync::Arc::new(bytes)
            })
            .collect()
    })
}

pub fn host_fonts() -> Vec<std::sync::Arc<Vec<u8>>> {
    host_fonts_cached().clone()
}

pub const HOST_ASSETS: [(&[u8], &[u8]); 3] = [
    (
        b"emergency/dummy1.png",
        include_bytes!("../../localization/assets/emergency/dummy1.png"),
    ),
    (
        b"emergency/dummy2.png",
        include_bytes!("../../localization/assets/emergency/dummy2.png"),
    ),
    (
        b"emergency/dummy3.png",
        include_bytes!("../../localization/assets/emergency/dummy3.png"),
    ),
];

pub fn create_switch_engine(
    data_root: &std::path::Path,
    save_root: &std::path::Path,
    ctx: &yu_render::wgpu::GpuContext,
) -> Result<yu_engine::engine::Engine, String> {
    let config = yu_host::EngineFactoryConfig {
        font_bytes: host_fonts(),
        prefetch_mb: Some(yu_host::create::HOST_PREFETCH_MB),
        asset_cache_mb: Some(yu_host::create::HOST_ASSET_CACHE_MB),
        yusub: yusub_bytes(),
        glyph_sheet: glyph_sheet_bytes(),
        subtitles: host_subtitles(),
        gpu_context: Some(ctx.clone()),
        font_fallback: false,
    };
    let project =
        yu_engine::project::Project::discover(data_root, None).map_err(|error| format!("project discover: {error}"))?;
    install_host_assets(&project)?;
    yu_host::create_engine_with_project(project, save_root, yu_engine::local_now(), &config)
}

pub fn install_host_assets(project: &yu_engine::project::Project) -> Result<(), String> {
    for (path, bytes) in HOST_ASSETS {
        project
            .overlay()
            .insert(path, bytes.to_vec())
            .map_err(|error| format!("overlay insert {} failed: {error}", String::from_utf8_lossy(path)))?;
    }
    for (path, compressed) in embedded_pack_assets() {
        let bytes =
            yu_host::create::decompress_z(compressed).map_err(|error| format!("pack asset decompress: {error}"))?;
        project
            .overlay()
            .insert(path, bytes)
            .map_err(|error| format!("overlay insert {} failed: {error}", String::from_utf8_lossy(path)))?;
    }
    Ok(())
}

mod localization_pack {
    include!(concat!(env!("OUT_DIR"), "/localization_pack.rs"));
}

fn embedded_pack_assets() -> &'static [(&'static [u8], &'static [u8])] {
    localization_pack::PACK_ASSETS_Z
}

pub fn host_subtitles() -> Vec<(Vec<u8>, Vec<u8>)> {
    localization_pack::SUBTITLES_Z
        .iter()
        .map(|(name, compressed)| {
            (
                name.to_vec(),
                yu_host::create::decompress_z(compressed).expect("embedded subtitle zlib decompress"),
            )
        })
        .collect()
}

pub fn splash_surface() -> Result<yu_render::core::Surface, String> {
    let (width, height, rgba) =
        yu_render::core::png::decode(include_bytes!("../../localization/assets/cgsys/splash.png"))?;
    let tex = yu_render::core::texture::Texture { width, height, rgba };
    let (dw, dh): (u32, u32) = (1024, 768);
    let crop_h = (i64::from(height) * i64::from(dw) / i64::from(dh)).min(i64::from(height));
    let y0 = (i64::from(height) - crop_h) / 2;
    let scaled = yu_render::core::scale_region(&tex, dw, dh, Some((0, y0, i64::from(dw) - 1, y0 + crop_h - 1)), true);
    Ok(yu_render::core::Surface {
        width: scaled.width,
        height: scaled.height,
        rgba: scaled.rgba,
    })
}

pub const SWITCH_GLYPH_SHEET: &str = "romfs:/fonts/glyph-sheet.yugs";

pub fn glyph_sheet_bytes() -> Option<yu_font::SheetBytes> {
    let bytes = match std::fs::read(SWITCH_GLYPH_SHEET) {
        Ok(bytes) => bytes,
        Err(error) => {
            log::warn!("glyph sheet {SWITCH_GLYPH_SHEET} unavailable: {error}; text falls back to the TTF");
            return None;
        }
    };
    if let Err(error) = yu_host::create::log_sheet(std::ffi::OsStr::new(SWITCH_GLYPH_SHEET), &bytes) {
        log::warn!("glyph sheet {SWITCH_GLYPH_SHEET} unusable: {error}");
        return None;
    }
    Some(yu_font::SheetBytes::new(bytes))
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
