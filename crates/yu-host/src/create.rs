use std::path::Path;
use std::sync::Arc;

use yu_engine::engine::Backend;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::project::Project;

#[derive(Clone, Default)]
pub struct EngineFactoryConfig {
    pub font_bytes: Vec<Arc<Vec<u8>>>,
    pub prefetch_mb: Option<usize>,
    pub asset_cache_mb: Option<usize>,
}

pub fn create_engine(data_root: &Path, save_root: &Path) -> Result<Engine, String> {
    create_engine_with_gpu(data_root, save_root, None, false)
}

pub fn create_engine_with_gpu(
    data_root: &Path,
    save_root: &Path,
    gpu_context: Option<yu_render::wgpu::GpuContext>,
    true_names: bool,
) -> Result<Engine, String> {
    create_engine_with_gpu_and_patch(data_root, save_root, None, gpu_context, true_names)
}

pub fn create_engine_with_gpu_and_patch(
    data_root: &Path,
    save_root: &Path,
    patch_root: Option<&Path>,
    gpu_context: Option<yu_render::wgpu::GpuContext>,
    true_names: bool,
) -> Result<Engine, String> {
    create_engine_at(
        data_root,
        save_root,
        patch_root,
        gpu_context,
        true_names,
        yu_engine::host_clock::local_now(),
    )
}

pub fn create_engine_at(
    data_root: &Path,
    save_root: &Path,
    patch_root: Option<&Path>,
    gpu_context: Option<yu_render::wgpu::GpuContext>,
    true_names: bool,
    local_time: Option<yu_model::HostLocalTime>,
) -> Result<Engine, String> {
    create_engine_configured(
        data_root,
        save_root,
        patch_root,
        gpu_context,
        true_names,
        local_time,
        &EngineFactoryConfig::default(),
    )
}

pub fn create_engine_configured(
    data_root: &Path,
    save_root: &Path,
    patch_root: Option<&Path>,
    gpu_context: Option<yu_render::wgpu::GpuContext>,
    true_names: bool,
    local_time: Option<yu_model::HostLocalTime>,
    config: &EngineFactoryConfig,
) -> Result<Engine, String> {
    let started = std::time::Instant::now();
    std::fs::create_dir_all(save_root)
        .map_err(|error| format!("failed to create the save directory {}: {error}", save_root.display()))?;
    let mut project = Project::discover(data_root, None).map_err(|error| error.to_string())?;
    log::info!(
        target: "yu-cli::engine",
        "startup: project discover={:.1}ms",
        started.elapsed().as_secs_f64() * 1000.0
    );
    if let Some(patch_root) = patch_root {
        project.set_patch_root(Some(patch_root.to_path_buf()));
        if patch_root.join("ysbin").is_dir() {
            project.set_loose_dir(Some(patch_root.to_path_buf()));
            project.set_source_order(yu_engine::project::SourceOrder::LooseFirst);
        }
    }
    let localized_scripts =
        data_root.join("ysbin").is_dir() || patch_root.is_some_and(|root| root.join("ysbin").is_dir());
    let patch_translation = patch_root
        .map(|root| root.join("translate.json"))
        .filter(|path| path.is_file());
    let local_translation = data_root.join("translate.json");
    let translation = if let Some(path) = patch_translation {
        Some(path)
    } else if local_translation.is_file() {
        Some(local_translation)
    } else {
        None
    };
    let patch = yu_engine::patch::PatchSelection::parse(if localized_scripts {
        "gbk"
    } else if translation.is_some() {
        "tunnel"
    } else {
        "original"
    })?;
    let tuning = yu_render::core::RenderTuning {
        prefetch: true,
        prefetch_mb: config.prefetch_mb.unwrap_or(192),
        asset_cache_mb: config.asset_cache_mb.unwrap_or(384),
        snapshot_defer: true,
        exact_compute: !cfg!(target_os = "horizon"),
        ..yu_render::core::RenderTuning::default()
    };
    let font_bytes = config.font_bytes.clone();
    let font = yu_engine::engine::preferred_host_font_choice(&font_bytes);
    let sys_root = data_root;
    let app_root = save_root;
    let options = EngineOptions {
        backend: if gpu_context.is_some() {
            Backend::Wgpu
        } else {
            Backend::Soft
        },
        gpu_backend: yu_render::wgpu::GpuBackend::Gl,
        gpu_context,
        font_bytes,
        font,
        font_lock: false,
        warm_text: true,
        save_root: Some(save_root.to_path_buf()),
        path_overrides: yu_engine::host_paths::HostPathOverrides {
            system_path: Some(sys_root.to_path_buf()),
            appdata_path: Some(app_root.to_path_buf()),
            personal_path: Some(sys_root.to_path_buf()),
            project_path: None,
        },
        math3d_position_scale: Some(1.28),
        movie_backend: yu_model::event::MovieBackend::Builtin,
        patch,
        script_key: Some(yu_engine::SCRIPT_KEY),
        translate: translation,
        true_names,
        tuning,
        local_time,
        ..EngineOptions::default()
    };
    let engine_started = std::time::Instant::now();
    let mut engine = Engine::new(project, options).map_err(|error| error.to_string())?;
    log::info!(
        target: "yu-cli::engine",
        "startup: Engine::new (boot+renderer+fonts)={:.1}ms",
        engine_started.elapsed().as_secs_f64() * 1000.0
    );
    prewarm_engine_assets(&mut engine)?;
    Ok(engine)
}

pub fn prewarm_engine_assets(engine: &mut Engine) -> Result<(), String> {
    let mut sound_prewarm: Vec<Vec<u8>> = (1..=6).map(|index| format!("SE/SYS{index:03}").into_bytes()).collect();
    sound_prewarm.extend([b"bgm/op".to_vec(), b"voice/NEM_M01_0980".to_vec()]);
    engine.prewarm_sound(sound_prewarm)?;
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
