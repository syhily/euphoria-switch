use std::io::Read;
use std::path::Path;
use std::sync::Arc;

use flate2::read::ZlibDecoder;
use yu_engine::engine::Backend;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::project::Project;

#[derive(Clone, Default)]
pub struct EngineFactoryConfig {
    pub font_bytes: Vec<Arc<Vec<u8>>>,
    pub prefetch_mb: Option<usize>,
    pub asset_cache_mb: Option<usize>,
    pub yusub: Option<Vec<u8>>,
    pub prefer_cpu: bool,
    #[cfg(feature = "wgpu-backend")]
    pub gpu_context: Option<yu_render::wgpu::GpuContext>,
    pub font_fallback: bool,
    pub host_fonts_only: bool,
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
    pub text_gpu: bool,
    pub asset_cache_mb: usize,
    pub prefer_font_family: bool,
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
        let font = if self.prefer_font_family {
            match yu_engine::engine::preferred_host_font_choice(&self.fonts) {
                FontChoice::HostFont(index) => {
                    let family = yu_font::families_from_bytes(&self.fonts[index])
                        .into_iter()
                        .next()
                        .unwrap_or_else(|| yu_engine::engine::DEFAULT_HOST_FONT_FAMILY.to_string());
                    FontChoice::Family(family)
                }
                other => other,
            }
        } else {
            FontChoice::HostFont(0)
        };
        let tuning = yu_render::core::RenderTuning {
            prefetch: true,
            prefetch_mb: 192,
            asset_cache_mb: self.asset_cache_mb,
            snapshot_defer: true,
            pipeline_prewarm: true,
            text_gpu: self.text_gpu,
            font_fallback: self.font_fallback,
            ..yu_render::core::RenderTuning::default()
        };
        let backend = select_backend(false, self.has_gpu());
        let options = EngineOptions {
            backend,
            render: true,
            font_bytes: self.fonts,
            font,
            host_fonts_only: true,
            warm_text: true,
            save_root: Some(self.save_root.clone()),
            path_overrides: yu_engine::host_paths::HostPathOverrides::for_game(&self.data_root, &self.save_root),
            yusub: self.yusub,
            subtitle_store,
            local_time: yu_engine::host_clock::local_now(),
            tuning,
            #[cfg(feature = "wgpu-backend")]
            gpu_context: self.gpu_context,
        };
        let mut engine = Engine::new(project, options).map_err(|e| format!("engine init: {e}"))?;
        prewarm_engine_assets(&mut engine)?;
        Ok(engine)
    }

    fn has_gpu(&self) -> bool {
        #[cfg(feature = "wgpu-backend")]
        {
            self.gpu_context.is_some()
        }
        #[cfg(not(feature = "wgpu-backend"))]
        {
            false
        }
    }
}

pub fn create_engine(data_root: &Path, save_root: &Path) -> Result<Engine, String> {
    create_engine_configured(
        data_root,
        save_root,
        yu_engine::host_clock::local_now(),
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
    let tuning = yu_render::core::RenderTuning {
        prefetch: true,
        prefetch_mb: config.prefetch_mb.unwrap_or(192),
        asset_cache_mb: config.asset_cache_mb.unwrap_or(384),
        snapshot_defer: true,
        font_fallback: config.font_fallback,
        text_gpu: !cfg!(target_os = "horizon"),
        ..yu_render::core::RenderTuning::default()
    };
    let font = yu_engine::engine::preferred_host_font_choice(&config.font_bytes);
    #[cfg(feature = "wgpu-backend")]
    let backend = select_backend(config.prefer_cpu, config.gpu_context.is_some());
    #[cfg(not(feature = "wgpu-backend"))]
    let backend = Backend::Soft;
    let options = EngineOptions {
        backend,
        #[cfg(feature = "wgpu-backend")]
        gpu_context: config.gpu_context.clone(),
        save_root: Some(save_root.to_path_buf()),
        path_overrides: yu_engine::host_paths::HostPathOverrides::for_game(data_root, save_root),
        font_bytes: config.font_bytes.clone(),
        font,
        warm_text: true,
        yusub: config.yusub.clone(),
        tuning,
        local_time,
        host_fonts_only: config.host_fonts_only,
        ..EngineOptions::default()
    };
    let mut engine = Engine::new(project, options).map_err(|error| error.to_string())?;
    prewarm_engine_assets(&mut engine)?;
    Ok(engine)
}

fn select_backend(prefer_cpu: bool, has_gpu_context: bool) -> Backend {
    #[cfg(feature = "wgpu-backend")]
    {
        if prefer_cpu || !has_gpu_context {
            Backend::Soft
        } else {
            Backend::Wgpu
        }
    }
    #[cfg(not(feature = "wgpu-backend"))]
    {
        let _ = (prefer_cpu, has_gpu_context);
        Backend::Soft
    }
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
