use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use flate2::read::ZlibDecoder;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::project::Project;

// target/macos-soak-evidence/l0-sweep/asset-{384,128,64,32}: nothing evicts above 32 MiB, and 32 MiB
// remigrates 0.09 keys/s in config (columns asset_evictions, asset_remigrations) with unchanged tick p95
// medians; the live set peaks at 69.3 MiB in title against the former 384 MiB.
pub const HOST_ASSET_CACHE_MB: usize = 32;

// target/macos-soak-evidence/l0-measure-3: the pool peaks at 30.5 MiB while the constant prewarm set is
// promoted (0.5 MiB/s, columns cpu_texture_prefetch, prefetch_hits) and nothing is promoted afterwards,
// because the static scan cannot see runtime `CG[FILE]` values; the old 192 MiB held 191 MiB unused.
pub const HOST_PREFETCH_MB: usize = 32;

#[derive(Clone, Default)]
pub struct EngineFactoryConfig {
    pub font_bytes: Vec<Arc<Vec<u8>>>,
    pub prefetch_mb: Option<usize>,
    pub asset_cache_mb: Option<usize>,
    pub yusub: Option<Vec<u8>>,
    pub subtitles: Vec<(Vec<u8>, Vec<u8>)>,
    #[cfg(feature = "wgpu-backend")]
    pub gpu_context: Option<yu_render::wgpu::GpuContext>,
    pub glyph_sheet: Option<yu_font::SheetBytes>,
    pub font_fallback: bool,
}

pub fn load_glyph_sheet_env() -> Result<Option<yu_font::SheetBytes>, String> {
    let Some(path) = std::env::var_os("YU_GLYPH_SHEET") else {
        return Ok(None);
    };
    let bytes = std::fs::read(&path).map_err(|e| format!("read glyph sheet {:?}: {e}", path))?;
    log_sheet(std::path::Path::new(&path).as_os_str(), &bytes)?;
    Ok(Some(yu_font::SheetBytes::new(bytes)))
}

pub fn log_sheet(path: &std::ffi::OsStr, raw: &[u8]) -> Result<(), String> {
    let sheet =
        yu_font::GlyphSheet::peek(raw).map_err(|diag| format!("parse glyph sheet {:?}: {:?}", path, diag.code))?;
    log::info!(
        target: "yu-host",
        "[glyph-sheet] loaded {:?}: families {:?}, {} groups, {} glyphs, {} blocks, {} bytes ({} index), styles {:?}",
        path,
        sheet.families,
        sheet.groups,
        sheet.glyphs,
        sheet.blocks,
        sheet.byte_len,
        sheet.index_bytes,
        sheet.styles
    );
    Ok(())
}

pub fn decompress_z(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut dec = ZlibDecoder::new(bytes);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)
        .map_err(|e| format!("zlib decompress failed: {e}"))?;
    Ok(out)
}

pub struct EmbeddedEngineSpec {
    pub data_root: std::path::PathBuf,
    pub save_root: std::path::PathBuf,
    pub assets: Vec<(String, Vec<u8>)>,
    pub fonts: Vec<Arc<Vec<u8>>>,
    pub subtitles: Vec<(Vec<u8>, Vec<u8>)>,
    pub yusub: Option<Vec<u8>>,
    pub font_fallback: bool,
    pub asset_cache_mb: usize,
    pub glyph_sheet: Option<yu_font::SheetBytes>,
    #[cfg(feature = "wgpu-backend")]
    pub gpu_context: Option<yu_render::wgpu::GpuContext>,
}

impl EmbeddedEngineSpec {
    pub fn build(self) -> Result<Engine, String> {
        let project = Project::discover(&self.data_root, None).map_err(|e| format!("project discover: {e}"))?;
        for (rel, bytes) in &self.assets {
            let key = rel.replace('/', "\\");
            project
                .overlay()
                .insert(key.as_bytes(), bytes.clone())
                .map_err(|d| format!("overlay insert {rel} failed: {d}"))?;
        }
        let subtitle_refs: Vec<(&[u8], &[u8])> = self
            .subtitles
            .iter()
            .map(|(n, b)| (n.as_slice(), b.as_slice()))
            .collect();
        let subtitle_store = yu_engine::subtitles::SubtitleStore::from_files(subtitle_refs);
        let font = yu_engine::engine::preferred_host_font_choice(&self.fonts);
        let tuning = yu_render::core::RenderTuning {
            prefetch: true,
            prefetch_mb: HOST_PREFETCH_MB,
            asset_cache_mb: self.asset_cache_mb,
            pipeline_prewarm: true,
            font_fallback: self.font_fallback,
            ..yu_render::core::RenderTuning::default()
        };
        let options = EngineOptions {
            render: true,
            font_bytes: self.fonts,
            font,
            warm_text: true,
            save_root: Some(self.save_root.clone()),
            path_overrides: yu_engine::host_paths::HostPathOverrides::for_game(&self.data_root, &self.save_root),
            yusub: self.yusub,
            subtitle_store,
            glyph_sheet: self.glyph_sheet,
            local_time: yu_engine::local_now(),
            tuning,
            #[cfg(feature = "wgpu-backend")]
            gpu_context: self.gpu_context,
        };
        let mut engine = Engine::new(project, options).map_err(|e| format!("engine init: {e}"))?;
        prewarm_engine_assets(&mut engine)?;
        Ok(engine)
    }
}

pub fn create_engine(data_root: &Path, save_root: &Path) -> Result<Engine, String> {
    create_engine_configured(
        data_root,
        save_root,
        yu_engine::local_now(),
        &EngineFactoryConfig::default(),
    )
}

pub fn create_engine_configured(
    data_root: &Path,
    save_root: &Path,
    local_time: Option<yu_model::clock::HostLocalTime>,
    config: &EngineFactoryConfig,
) -> Result<Engine, String> {
    let project = Project::discover(data_root, None).map_err(|error| error.to_string())?;
    build_engine(project, data_root, save_root, local_time, config)
}

pub fn create_engine_with_project(
    project: Project,
    save_root: &Path,
    local_time: Option<yu_model::clock::HostLocalTime>,
    config: &EngineFactoryConfig,
) -> Result<Engine, String> {
    let data_root = project.root().to_path_buf();
    build_engine(project, &data_root, save_root, local_time, config)
}

fn build_engine(
    project: Project,
    data_root: &Path,
    save_root: &Path,
    local_time: Option<yu_model::clock::HostLocalTime>,
    config: &EngineFactoryConfig,
) -> Result<Engine, String> {
    let glyph_sheet = match config.glyph_sheet.clone() {
        Some(bytes) => Some(bytes),
        None => load_glyph_sheet_env()?,
    };
    let tuning = yu_render::core::RenderTuning {
        prefetch: true,
        prefetch_mb: config.prefetch_mb.unwrap_or(HOST_PREFETCH_MB),
        asset_cache_mb: config.asset_cache_mb.unwrap_or(HOST_ASSET_CACHE_MB),
        font_fallback: config.font_fallback,
        ..yu_render::core::RenderTuning::default()
    };
    let font = yu_engine::engine::preferred_host_font_choice(&config.font_bytes);
    let subtitle_store = if config.subtitles.is_empty() {
        None
    } else {
        yu_engine::subtitles::SubtitleStore::from_files(
            config
                .subtitles
                .iter()
                .map(|(name, bytes)| (name.as_slice(), bytes.as_slice())),
        )
    };
    let options = EngineOptions {
        subtitle_store,
        #[cfg(feature = "wgpu-backend")]
        gpu_context: config.gpu_context.clone(),
        save_root: Some(save_root.to_path_buf()),
        path_overrides: yu_engine::host_paths::HostPathOverrides::for_game(data_root, save_root),
        font_bytes: config.font_bytes.clone(),
        font,
        warm_text: true,
        yusub: config.yusub.clone(),
        tuning,
        glyph_sheet,
        local_time,
        ..EngineOptions::default()
    };
    let mut engine = Engine::new(project, options).map_err(|error| error.to_string())?;
    prewarm_engine_assets(&mut engine)?;
    Ok(engine)
}

pub fn prewarm_engine_assets(engine: &mut Engine) -> Result<(), String> {
    let sound_prewarm: Vec<Vec<u8>> = (1..=6).map(|index| format!("SE/SYS{index:03}").into_bytes()).collect();
    engine.prewarm_sound(sound_prewarm)?;
    #[cfg(feature = "wgpu-backend")]
    if let Some(renderer) = engine.wgpu_renderer_mut() {
        let mut keys: Vec<Vec<u8>> = [
            "back_system",
            "btn_tab_system_bt3",
            "btn_tab_text_bt3",
            "sound/btn_preset1_bt3",
            "sound/btn_preset2_bt3",
            "back_text",
            "back_sound",
            "back_voice",
            "text/preview_mes",
            "text/preview_log",
        ]
        .iter()
        .map(|name| format!("cgsys/config/{name}").into_bytes())
        .collect();
        keys.extend([0, 1, 2, 3, 4, 5, 6, 7, 99].map(|i| format!("cgsys/config/voice/btn_s{i:02}_bt4").into_bytes()));
        keys.extend([
            b"cgsys/wide_left".to_vec(),
            b"cgsys/wide_right".to_vec(),
            b"cgsys/trayicon".to_vec(),
        ]);
        keys.extend([b"cgsys/title/back_43".to_vec(), b"cgsys/title/back_53".to_vec()]);
        keys.extend(
            ["tab_sound", "tab_voice", "cfginit", "title", "back"]
                .map(|name| format!("cgsys/config/btn_{name}_bt3").into_bytes()),
        );
        keys.extend(
            [
                "screenleft",
                "screenright",
                "off",
                "subete",
                "30",
                "10",
                "5",
                "nashi",
                "tasktray",
                "esc1",
                "esc2",
                "esc3",
            ]
            .map(|name| format!("cgsys/config/system/btn_{name}_bt3").into_bytes()),
        );
        keys.extend(
            [
                "system/btn_check",
                "text/btn_check",
                "sound/btn_mute",
                "sound/btn_test",
                "sound/btn_check",
                "voice/btn_test",
                "voice/btn_mute",
            ]
            .map(|name| format!("cgsys/config/{name}_bt4").into_bytes()),
        );
        renderer.queue_warm_uploads(keys);
    }
    Ok(())
}
