use std::path::Path;

use yu_engine::engine::{Backend, Engine, EngineOptions, FontChoice};
use yu_engine::project::Project;

#[cfg(target_os = "horizon")]
mod audio;
#[cfg(any(target_os = "horizon", test))]
mod audio_ring;
#[cfg(target_os = "horizon")]
mod gpu;
#[cfg(any(target_os = "horizon", test))]
mod input;
#[cfg(target_os = "horizon")]
mod sdl;
#[cfg(any(target_os = "horizon", test))]
mod viewport;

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
            Err(format!("failed to mount the system save data: 0x{result:08x}"))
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

/// `true_names` = 真名显示策略(重温/鉴赏):两段式名签的显示串改取右段。
pub fn create_engine_with_gpu(
    data_root: &Path,
    save_root: &Path,
    gpu_context: Option<yu_render::wgpu::GpuContext>,
    true_names: bool,
) -> Result<Engine, String> {
    std::fs::create_dir_all(save_root)
        .map_err(|error| format!("failed to create the save directory {}: {error}", save_root.display()))?;
    let project = Project::discover(data_root, None).map_err(|error| error.to_string())?;
    let localized_scripts = data_root.join("ysbin").is_dir();
    let translation = data_root.join("translate.json");
    let patch = yu_engine::patch::PatchSelection::parse(if localized_scripts {
        "gbk"
    } else if translation.is_file() {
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
    let options = EngineOptions {
        backend: if cfg!(target_os = "horizon") {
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
        script_key: Some([0x78, 0x1b, 0x73, 0x30]),
        translate: translation.is_file().then_some(translation),
        true_names,
        tuning,
        local_time: yu_engine::host_clock::local_now(),
        ..EngineOptions::default()
    };
    Engine::new(project, options).map_err(|error| error.to_string())
}

#[cfg(target_os = "horizon")]
pub fn run() -> Result<(), String> {
    let system_save = SystemSave::mount()?;
    system_save.migrate_legacy();
    let _system_save = system_save;
    let romfs = RomFs::mount();
    let data_root = if romfs.0 && Path::new(SWITCH_ROMFS_DATA_ROOT).join("pac").is_dir() {
        SWITCH_ROMFS_DATA_ROOT
    } else {
        SWITCH_DATA_ROOT
    };
    let mut display = sdl::Display::new(1024, 768)?;
    let context = gpu::context()?;
    let mut presenter = gpu::GpuPresenter::new(&context)?;
    // 真名显示策略(重温/鉴赏):`sdmc:/switch/euphoria/true_names.txt`
    // 写 `1`/`true`/`on` 即启用;两段式名签 `显示名／真名` 的名牌/回放
    // 显示串改取右段真名,台词前缀照常被剪除。文件缺失/无法解析 = 官方
    // 行为(只显示左段)。
    let true_names = std::fs::read_to_string("sdmc:/switch/euphoria/true_names.txt")
        .map(|text| {
            matches!(text.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes")
        })
        .unwrap_or(false);
    let engine_result = create_engine_with_gpu(
        Path::new(data_root),
        Path::new(SWITCH_SAVE_ROOT),
        Some(context),
        true_names,
    );
    let mut engine = engine_result?;
    if true_names {
        log::info!(target: "yu-host-switch", "true_names: on (replay shows true names)");
    }
    // 可选:限制每个任务每帧的 VM 命令数(把设置页/存档页那种
    // 单帧上百万条脚本的入场批量摊到多帧,避免一次性长冻结)。
    // 默认关闭以保持与官方同构的泵调度;`sdmc:/switch/euphoria/pump_cap.txt`
    // 写一个十进制命令数即启用(建议 100000,正常帧只有 2–3 万条)。
    // 幂等:文件不存在/解析失败都不改变默认行为。
    if let Ok(text) = std::fs::read_to_string("sdmc:/switch/euphoria/pump_cap.txt") {
        if let Ok(cap) = text.trim().parse::<usize>() {
            if cap > 0 {
                engine.set_pump_cap(Some(cap));
            }
        }
    }
    // 帧预算:立绘切换这类单帧上万条命令的演出脚本在 Switch CPU 上会把
    // 一帧撑到几十毫秒,表现为每次人物切换卡顿。默认 12ms(16.6ms 帧预算
    // 留出合成/呈现余量):VM 泵到点即在命令边界让出,剩余命令下一帧续跑,
    // 演出总时长不变,单帧不再超支。`frame_budget_ms.txt` 写 0 关闭、其他
    // 十进制数覆盖默认;文件缺失 = 默认开启。
    let mut frame_budget_ms: Option<u64> = Some(12);
    if let Ok(text) = std::fs::read_to_string("sdmc:/switch/euphoria/frame_budget_ms.txt") {
        if let Ok(value) = text.trim().parse::<u64>() {
            frame_budget_ms = if value == 0 { None } else { Some(value) };
        }
    }
    engine.set_frame_budget_ms(frame_budget_ms);
    let audio = audio::Audio::new()?;
    engine.attach_audio(Box::new(audio.clone()));
    let frame_interval = std::time::Duration::from_secs_f64(1.0 / 60.0);
    let mut next_frame = std::time::Instant::now();
    while !display.quit_requested() && !engine.lifecycle().is_terminal() {
        display.poll_events(&mut engine);
        let _frame = engine.tick_realtime().map_err(|error| error.to_string())?;
        presenter.present(&engine, display.cursor_position())?;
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
