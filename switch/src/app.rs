use std::path::Path;
use std::time::Duration;
use std::time::Instant;

use yu_engine::engine::Engine;
use yu_host::cursor::PointerVisibility;
use yu_host::enable_emergency_escape;

use crate::SWITCH_DATA_ROOT;
use crate::SWITCH_LEGACY_SAVE_ROOT;
use crate::SWITCH_ROMFS_DATA_ROOT;
use crate::SWITCH_SAVE_ROOT;
use crate::audio::Audio;
use crate::display::Display;
use crate::gpu;
use crate::host_fonts;
use crate::presenter::GpuPresenter;

fn migrate_legacy_saves(save: &yu_horizon::SystemSave) {
    let system_has_saves = std::fs::read_dir(SWITCH_SAVE_ROOT).is_ok_and(|entries| {
        entries
            .flatten()
            .any(|entry| entry.path().extension().is_some_and(|ext| ext == "sd"))
    });
    if system_has_saves {
        return;
    }
    let Ok(entries) = std::fs::read_dir(SWITCH_LEGACY_SAVE_ROOT) else {
        return;
    };
    let mut copied = false;
    for entry in entries.flatten() {
        let path = entry.path();
        if !entry.file_type().is_ok_and(|kind| kind.is_file()) || path.extension().is_none_or(|ext| ext != "sd") {
            continue;
        }
        let destination = Path::new(SWITCH_SAVE_ROOT).join(entry.file_name());
        copied |= std::fs::copy(path, destination).is_ok();
    }
    if copied {
        let _ = save.commit();
    }
}

fn create_switch_engine(
    data_root: &Path,
    save_root: &Path,
    patch_root: Option<&Path>,
    context: &yu_render::wgpu::GpuContext,
) -> Result<Engine, String> {
    let config = yu_host::EngineFactoryConfig {
        font_bytes: host_fonts(),
        prefetch_mb: Some(64),
        asset_cache_mb: Some(128),
    };
    yu_host::create_engine_configured(
        data_root,
        save_root,
        patch_root,
        Some(context.clone()),
        false,
        yu_engine::host_clock::local_now(),
        &config,
    )
}

pub fn run() -> Result<(), String> {
    yu_horizon::install_exception_handler();

    let (system_save, save_root): (Option<yu_horizon::SystemSave>, &str) = match yu_horizon::SystemSave::mount() {
        Ok(save) => (Some(save), SWITCH_SAVE_ROOT),
        Err(_) => (None, SWITCH_LEGACY_SAVE_ROOT),
    };
    if let Some(save) = &system_save {
        migrate_legacy_saves(save);
    }
    let romfs = yu_horizon::RomFs::mount();
    let mounted = romfs.is_some();
    let (data_root, patch_root) = if mounted && Path::new(SWITCH_ROMFS_DATA_ROOT).join("pac").is_dir() {
        (SWITCH_ROMFS_DATA_ROOT, None)
    } else {
        (SWITCH_DATA_ROOT, mounted.then_some(Path::new(SWITCH_ROMFS_DATA_ROOT)))
    };
    let mut display = match Display::new(1024, 768) {
        Ok(display) => display,
        Err(error) => {
            return Err(error);
        }
    };
    let context = match gpu::context() {
        Ok(context) => context,
        Err(error) => {
            return Err(error);
        }
    };
    let mut presenter = GpuPresenter::new(&context)?;

    let engine_result = create_switch_engine(Path::new(data_root), Path::new(save_root), patch_root, &context);
    let mut engine = engine_result?;

    let audio = Audio::new(&display.sdl().audio()?)?;
    engine.attach_audio(Box::new(audio));
    let frame_interval = Duration::from_secs_f64(1.0 / 60.0);
    let mut next_frame = Instant::now();
    let started = Instant::now();
    let mut visibility = PointerVisibility::new(display.cursor_position());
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
            let hand = yu_host::cursor::pointer_hand(engine.input_settings(), engine.last_frame(), cursor);
            presenter.present(&context, &engine, cursor, hand, visible)?;
        }
        if presenter.requires_frame_pacing() {
            next_frame += frame_interval;
            let now = Instant::now();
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
