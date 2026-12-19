#[cfg(target_os = "horizon")]
use std::path::Path;

#[cfg(target_os = "horizon")]
const SWITCH_LEGACY_SAVE_ROOT: &str = "sdmc:/switch/euphoria/save";

#[cfg(target_os = "horizon")]
fn migrate_legacy_saves(save: &yu_platform::horizon::SystemSave) {
    use crate::SWITCH_SAVE_ROOT;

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

#[cfg(target_os = "horizon")]
pub fn run() -> Result<(), String> {
    use yu_platform::horizon::RomFs;
    use yu_platform::horizon::SystemSave;

    use crate::SWITCH_DATA_ROOT;
    use crate::SWITCH_ROMFS_DATA_ROOT;
    use crate::SWITCH_SAVE_ROOT;
    use crate::audio;
    use crate::create_engine_with_gpu_and_patch;
    use crate::cursor;
    use crate::enable_emergency_escape;
    use crate::gpu;
    use crate::sdl;

    let system_save =
        SystemSave::mount().map_err(|result| format!("failed to mount the system save data: 0x{result:08x}"))?;
    migrate_legacy_saves(&system_save);
    let romfs = RomFs::mount();
    let mounted = romfs.is_some();
    let (data_root, patch_root) = if mounted && Path::new(SWITCH_ROMFS_DATA_ROOT).join("pac").is_dir() {
        (SWITCH_ROMFS_DATA_ROOT, None)
    } else {
        (SWITCH_DATA_ROOT, mounted.then_some(Path::new(SWITCH_ROMFS_DATA_ROOT)))
    };
    let mut display = sdl::Display::new(1024, 768)?;
    let context = gpu::context()?;
    let mut presenter = gpu::GpuPresenter::new(&context)?;

    let true_names = std::fs::read_to_string("sdmc:/switch/euphoria/true_names.txt")
        .map(|text| matches!(text.trim().to_ascii_lowercase().as_str(), "1" | "true" | "on" | "yes"))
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
        log::info!(target: "yu-host", "true_names: on (replay shows true names)");
    }

    if let Ok(text) = std::fs::read_to_string("sdmc:/switch/euphoria/pump_cap.txt") {
        if let Ok(cap) = text.trim().parse::<usize>() {
            if cap > 0 {
                engine.set_pump_cap(Some(cap));
            }
        }
    }

    let audio = audio::Audio::new(&display.sdl().audio()?)?;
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
