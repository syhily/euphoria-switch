use std::path::Path;
use std::time::Duration;
use std::time::Instant;

use yu_engine::engine::Engine;
use yu_host::cursor::PointerVisibility;
use yu_host::enable_emergency_escape;

use crate::SWITCH_DATA_ROOT;
use crate::SWITCH_DIAG_DIR;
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

fn boot_stage(stage: &str) {
    let _ = std::fs::write(format!("{SWITCH_DIAG_DIR}/boot.txt"), format!("{stage}\n"));
}

fn create_switch_engine(
    data_root: &Path,
    save_root: &Path,
    patch_root: Option<&Path>,
    context: yu_render::wgpu::GpuContext,
    true_names: bool,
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
        Some(context),
        true_names,
        yu_engine::host_clock::local_now(),
        &config,
    )
}

pub fn run() -> Result<(), String> {
    yu_horizon::install_exception_handler();
    let _ = std::fs::create_dir_all(SWITCH_DIAG_DIR);
    boot_stage("01 enter run");

    let (system_save, save_root): (Option<yu_horizon::SystemSave>, &str) = match yu_horizon::SystemSave::mount() {
        Ok(save) => {
            boot_stage("02 system save mounted");
            (Some(save), SWITCH_SAVE_ROOT)
        }
        Err(result) => {
            boot_stage(&format!("02 system save failed 0x{result:08x}, using sdmc save"));
            (None, SWITCH_LEGACY_SAVE_ROOT)
        }
    };
    if let Some(save) = &system_save {
        migrate_legacy_saves(save);
    }
    boot_stage("03 legacy saves migrated");
    let romfs = yu_horizon::RomFs::mount();
    boot_stage(&format!("04 romfs mounted={}", romfs.is_some()));
    let mounted = romfs.is_some();
    let (data_root, patch_root) = if mounted && Path::new(SWITCH_ROMFS_DATA_ROOT).join("pac").is_dir() {
        (SWITCH_ROMFS_DATA_ROOT, None)
    } else {
        (SWITCH_DATA_ROOT, mounted.then_some(Path::new(SWITCH_ROMFS_DATA_ROOT)))
    };
    let mut display = match Display::new(1024, 768) {
        Ok(display) => display,
        Err(error) => {
            boot_stage(&format!("05 display failed: {error}"));
            return Err(error);
        }
    };
    boot_stage("05 display created");
    let context = match gpu::context() {
        Ok(context) => context,
        Err(error) => {
            boot_stage(&format!("06 gpu context failed: {error}"));
            return Err(error);
        }
    };
    boot_stage("06 gpu context created");
    let mut presenter = GpuPresenter::new(&context)?;
    boot_stage("07 presenter created");

    let true_names = std::fs::read_to_string(format!("{SWITCH_DIAG_DIR}/true_names.txt"))
        .is_ok_and(|text| matches!(text.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"));
    boot_stage("08 engine creating");
    let engine_result = create_switch_engine(
        Path::new(data_root),
        Path::new(save_root),
        patch_root,
        context,
        true_names,
    );
    let mut engine = engine_result?;
    boot_stage("09 engine created");
    if true_names {
        log::info!(target: "euphoria_switch", "true_names: on (replay shows true names)");
    }

    if let Ok(text) = std::fs::read_to_string(format!("{SWITCH_DIAG_DIR}/pump_cap.txt"))
        && let Ok(cap) = text.trim().parse::<usize>()
        && cap > 0
    {
        engine.set_pump_cap(Some(cap));
    }

    let audio = Audio::new(&display.sdl().audio()?)?;
    engine.attach_audio(Box::new(audio));
    boot_stage("10 audio ready, entering main loop");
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
            presenter.present(&engine, cursor, hand, visible)?;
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
