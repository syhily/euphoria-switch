use std::path::Path;

use yu_engine::engine::{Backend, Engine, EngineOptions, FontChoice};
#[cfg(target_os = "horizon")]
use yu_engine::engine::AudioOut;
use yu_engine::project::Project;

#[cfg(target_os = "horizon")]
mod audio;
#[cfg(target_os = "horizon")]
mod gpu;
#[cfg(target_os = "horizon")]
mod sdl;

pub const SWITCH_DATA_ROOT: &str = "sdmc:/switch/euphoria/game";
pub const SWITCH_ROMFS_DATA_ROOT: &str = "romfs:/game";
pub const SWITCH_SAVE_ROOT: &str = "sdmc:/switch/euphoria/save";

static FONT: &[u8] = include_bytes!("../../../../patch/fonts/NotoSansCJKsc-Regular.otf");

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

pub fn create_engine(data_root: &Path, save_root: &Path) -> Result<Engine, String> {
    std::fs::create_dir_all(save_root)
        .map_err(|error| format!("创建存档目录 {} 失败: {error}", save_root.display()))?;
    let project = Project::discover(data_root, None).map_err(|error| error.to_string())?;
    let localized_scripts = data_root.join("ysbin").is_dir();
    let translation = data_root.join("translate.json");
    let patch = yu_engine::patch::PatchSelection::parse(if localized_scripts {
        "gbk"
    } else {
        "original"
    })?;
    let mut tuning = yu_render_core::RenderTuning::default();
    tuning.asset_cache_mb = 384;
    let options = EngineOptions {
        backend: Backend::Wgpu,
        gpu_backend: yu_backend_wgpu::GpuBackend::Gl,
        font_bytes: vec![FONT.to_vec()],
        font: FontChoice::HostFont(0),
        font_lock: true,
        warm_text: true,
        save_root: Some(save_root.to_path_buf()),
        math3d_position_scale: Some(1.28),
        movie_backend: yu_rt::event::MovieBackend::Builtin,
        patch,
        script_key: Some([0x78, 0x1b, 0x73, 0x30]),
        translate: translation.is_file().then_some(translation),
        tuning,
        local_time: yu_engine::host_clock::local_now(),
        ..EngineOptions::default()
    };
    Engine::new(project, options).map_err(|error| error.to_string())
}

#[cfg(target_os = "horizon")]
pub fn run() -> Result<(), String> {
    let romfs = RomFs::mount();
    let data_root = if romfs.0 && Path::new(SWITCH_ROMFS_DATA_ROOT).join("pac").is_dir() {
        SWITCH_ROMFS_DATA_ROOT
    } else {
        SWITCH_DATA_ROOT
    };
    let mut display = sdl::Display::new(1024, 768)?;
    let renderer_name = display.renderer_name();
    display.start_loading()?;
    let engine_result = create_engine(Path::new(data_root), Path::new(SWITCH_SAVE_ROOT));
    display.stop_loading();
    display.release_video();
    let mut engine = engine_result?;
    let mut presenter = gpu::GpuPresenter::new(&engine)?;
    let audio = audio::Audio::new()?;
    engine.attach_audio(Box::new(audio.clone()));
    while !display.quit_requested() && !engine.lifecycle().is_terminal() {
        display.poll_events(&mut engine);
        let _frame = engine.tick_realtime().map_err(|error| error.to_string())?;
        audio.pump()?;
        presenter.present(&engine, display.cursor_position())?;
        if engine.frame() % 300 == 0 {
            let _ = std::fs::write(
                "sdmc:/switch/euphoria/runtime.txt",
                format!(
                    "renderer={renderer_name}\npresentation=1280x720\nframe={}\nboot_ms={:.2}\ntick_avg_ms={:.2}\nrender_avg_ms={:.2}\naudio_latency_ms={}\n",
                    engine.frame(),
                    engine.boot_ms(),
                    engine.tick_avg_ms(),
                    engine.render_avg_ms(),
                    audio.latency_ms()
                ),
            );
        }
        std::thread::yield_now();
    }
    Ok(())
}

#[cfg(not(target_os = "horizon"))]
pub fn run() -> Result<(), String> {
    Err("euphoria-switch 需要在 Horizon/Switch 目标上运行；桌面验证请使用 euphoria-smoke".into())
}

#[cfg(target_os = "horizon")]
pub fn report_error(error: &str) {
    eprintln!("euphoria-switch: {error}");
    let _ = std::fs::create_dir_all("sdmc:/switch/euphoria");
    let _ = std::fs::write("sdmc:/switch/euphoria/error.txt", error);
    sdl::show_error(error);
}

#[cfg(not(target_os = "horizon"))]
pub fn report_error(error: &str) {
    eprintln!("euphoria-switch: {error}");
}
