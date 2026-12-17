use std::path::Path;

use yu_engine::engine::{Backend, Engine, EngineOptions, FontChoice};
use yu_engine::project::Project;

#[cfg(any(target_os = "horizon", test))]
mod audio;
#[cfg(any(target_os = "horizon", test))]
mod audio_ring;
#[cfg(any(target_os = "horizon", test))]
mod cursor;
mod emergency;
mod game_config;
#[cfg(target_os = "horizon")]
mod gpu;
#[cfg(any(target_os = "horizon", test))]
mod input;
#[cfg(any(target_os = "horizon", test))]
mod sdl;
#[cfg(any(target_os = "horizon", test))]
mod viewport;

pub use emergency::enable_emergency_escape;

pub const SWITCH_DATA_ROOT: &str = "sdmc:/switch/euphoria/game";
pub const SWITCH_ROMFS_DATA_ROOT: &str = "romfs:/game";
pub const SWITCH_SAVE_ROOT: &str = "save:/";
#[cfg(target_os = "horizon")]
const SWITCH_LEGACY_SAVE_ROOT: &str = "sdmc:/switch/euphoria/save";

static FONT_MISANS: &[u8] = include_bytes!("../../../../switch/assets/fonts/MiSans.ttf");
static FONT_OPPOSANS: &[u8] = include_bytes!("../../../../switch/assets/fonts/OPPOSans.ttf");
static FONT_OPPOSERIF: &[u8] = include_bytes!("../../../../switch/assets/fonts/OPPOSerif.ttf");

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
    local_time: Option<yu_rt::HostLocalTime>,
) -> Result<Engine, String> {
    std::fs::create_dir_all(save_root).map_err(|error| {
        format!(
            "failed to create the save directory {}: {error}",
            save_root.display()
        )
    })?;
    let mut project = Project::discover(data_root, None).map_err(|error| error.to_string())?;
    if let Some(patch_root) = patch_root {
        project.set_patch_root(Some(patch_root.to_path_buf()));
    }
    let localized_scripts = data_root.join("ysbin").is_dir();
    let local_translation = data_root.join("translate.json");
    let translation = if local_translation.is_file() {
        Some(local_translation)
    } else {
        patch_root
            .map(|root| root.join("translate.json"))
            .filter(|path| path.is_file())
    };
    let patch = yu_engine::patch::PatchSelection::parse(if localized_scripts {
        "gbk"
    } else if translation.is_some() {
        "tunnel"
    } else {
        "original"
    })?;
    let mut tuning = yu_render::core::RenderTuning::default();
    tuning.prefetch = true;
    tuning.prefetch_mb = 192;
    tuning.asset_cache_mb = 384;
    tuning.snapshot_defer = true;
    tuning.bilinear_scale = true;
    tuning.asset_timing = std::env::var_os("YU_ASSET_TIMING").is_some();
    #[cfg(target_os = "horizon")]
    {
        tuning.png_backend = yu_render::core::PngBackend::Libpng;
    }
    let options = EngineOptions {
        backend: if cfg!(target_os = "horizon") || gpu_context.is_some() {
            Backend::Wgpu
        } else {
            Backend::Soft
        },
        gpu_backend: yu_render::wgpu::GpuBackend::Gl,
        gpu_context,
        font_bytes: vec![
            FONT_MISANS.to_vec(),
            FONT_OPPOSANS.to_vec(),
            FONT_OPPOSERIF.to_vec(),
        ],
        font: FontChoice::HostFont(0),
        font_lock: false,
        warm_text: true,
        save_root: Some(save_root.to_path_buf()),
        path_overrides: yu_engine::host_paths::HostPathOverrides {
            system_path: Some(data_root.to_path_buf()),
            appdata_path: Some(save_root.to_path_buf()),
            personal_path: Some(data_root.to_path_buf()),
            ..Default::default()
        },
        math3d_position_scale: Some(1.28),
        movie_backend: yu_rt::event::MovieBackend::Builtin,
        patch,
        script_key: Some(game_config::SCRIPT_KEY),
        translate: translation,
        true_names,
        tuning,
        local_time,
        ..EngineOptions::default()
    };
    let mut engine = Engine::new(project, options).map_err(|error| error.to_string())?;
    let mut sound_prewarm: Vec<Vec<u8>> = (1..=6)
        .map(|index| format!("SE/SYS{index:03}").into_bytes())
        .collect();
    sound_prewarm.extend([b"bgm/op".to_vec(), b"voice/NEM_M01_0980".to_vec()]);
    engine.prewarm_sound(sound_prewarm)?;
    if let Some(renderer) = engine.wgpu_renderer_mut() {
        let mut keys: Vec<_> = [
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
        keys.extend(
            [0, 1, 2, 3, 4, 5, 6, 7, 99]
                .map(|i| format!("cgsys/config/voice/btn_s{i:02}_bt4").into_bytes()),
        );
        keys.extend([b"cgsys/wide_left".to_vec(), b"cgsys/wide_right".to_vec()]);
        keys.extend([
            b"cgsys/title/back_43".to_vec(),
            b"cgsys/title/back_53".to_vec(),
        ]);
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
    Ok(engine)
}

#[cfg(target_os = "horizon")]
pub fn run() -> Result<(), String> {
    let system_save = SystemSave::mount()?;
    system_save.migrate_legacy();
    let _system_save = system_save;
    let romfs = RomFs::mount();
    let (data_root, patch_root) =
        if romfs.0 && Path::new(SWITCH_ROMFS_DATA_ROOT).join("pac").is_dir() {
            (SWITCH_ROMFS_DATA_ROOT, None)
        } else {
            (
                SWITCH_DATA_ROOT,
                romfs.0.then_some(Path::new(SWITCH_ROMFS_DATA_ROOT)),
            )
        };
    let mut display = sdl::Display::new(1024, 768)?;
    let context = gpu::context()?;
    let mut presenter = gpu::GpuPresenter::new(&context)?;

    let true_names = std::fs::read_to_string("sdmc:/switch/euphoria/true_names.txt")
        .map(|text| {
            matches!(
                text.trim().to_ascii_lowercase().as_str(),
                "1" | "true" | "on" | "yes"
            )
        })
        .unwrap_or(false);
    let engine_result = create_engine_with_gpu_and_patch(
        Path::new(data_root),
        Path::new(SWITCH_SAVE_ROOT),
        patch_root,
        Some(context),
        true_names,
    );
    let mut engine = engine_result?;
    if true_names {
        log::info!(target: "yu-host-switch", "true_names: on (replay shows true names)");
    }

    if let Ok(text) = std::fs::read_to_string("sdmc:/switch/euphoria/pump_cap.txt") {
        if let Ok(cap) = text.trim().parse::<usize>() {
            if cap > 0 {
                engine.set_pump_cap(Some(cap));
            }
        }
    }

    let audio = audio::Audio::new()?;
    engine.attach_audio(Box::new(audio.clone()));
    let frame_interval = std::time::Duration::from_secs_f64(1.0 / 60.0);
    let mut next_frame = std::time::Instant::now();
    let started = std::time::Instant::now();
    let mut visibility = cursor::PointerVisibility::new(display.cursor_position());
    while !display.quit_requested() && !engine.lifecycle().is_terminal() {
        enable_emergency_escape(&mut engine);
        display.poll_events(&mut engine);
        let frame = engine.tick_realtime().map_err(|error| error.to_string())?;
        display.follow_engine_cursor(engine.cursor());
        let cursor = display.cursor_position();
        let visible = visibility.visible(
            engine.input_settings(),
            cursor,
            |code| engine.input_counter(i64::from(code)).unwrap_or(0),
            started.elapsed().as_millis() as u64,
        );
        if frame.report.rendered {
            let hand = cursor::pointer_hand(engine.input_settings(), engine.last_frame(), cursor);
            presenter.present(&engine, cursor, hand, visible)?;
        }
        if presenter.requires_frame_pacing() {
            next_frame += frame_interval;
            let now = std::time::Instant::now();
            if next_frame > now {
                std::thread::sleep(next_frame - now);
            } else {
                next_frame = now;
            }
        } else {
            std::thread::yield_now();
        }
    }
    Ok(())
}

#[cfg(not(target_os = "horizon"))]
pub fn run() -> Result<(), String> {
    Err("euphoria-switch must run on the Horizon/Switch target; use euphoria-smoke for desktop verification".into())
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
