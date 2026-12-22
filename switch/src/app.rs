use std::path::Path;
use std::time::Instant;

use yu_engine::engine::Engine;
use yu_host::cursor::PointerVisibility;
use yu_host::enable_emergency_escape;

use crate::SWITCH_DATA_ROOT;
use crate::SWITCH_LEGACY_SAVE_ROOT;
use crate::SWITCH_ROMFS_DATA_ROOT;
use crate::SWITCH_SAVE_ROOT;
use crate::app_flow::AppLoop;
use crate::app_flow::FramePace;
use crate::app_flow::LoopAction;
use crate::audio::Audio;
use crate::display::Display;
use crate::gpu;
use crate::host_fonts;
use crate::presenter::GpuPresenter;

fn migrate_legacy_saves(save: &yu_save::SystemSave) {
    match yu_save::migrate_missing_save_files(Path::new(SWITCH_SAVE_ROOT), Path::new(SWITCH_LEGACY_SAVE_ROOT)) {
        Ok(copied) => {
            if copied > 0 {
                let _ = save.commit();
            }
        }
        Err(error) => log::warn!("legacy save migration failed: {error}"),
    }
}

fn create_switch_engine(
    data_root: &Path,
    save_root: &Path,
    context: &yu_render::wgpu::GpuContext,
) -> Result<Engine, String> {
    let yusub = crate::yusub_bytes();
    let romfs_translate = Path::new(SWITCH_ROMFS_DATA_ROOT).join("translate.json");
    let translate_path = if yusub.is_none() && romfs_translate.is_file() {
        Some(romfs_translate)
    } else {
        None
    };
    let config = yu_host::EngineFactoryConfig {
        font_bytes: host_fonts(),
        prefetch_mb: Some(64),
        asset_cache_mb: Some(128),
        yusub,
        translate_path,
    };
    yu_host::create_engine_configured(
        data_root,
        save_root,
        None,
        Some(context.clone()),
        false,
        yu_engine::host_clock::local_now(),
        &config,
    )
}

pub fn run() -> Result<(), String> {
    crate::horizon::install_exception_handler();

    let (system_save, save_root): (Option<yu_save::SystemSave>, &str) = match yu_save::SystemSave::mount() {
        Ok(save) => (Some(save), SWITCH_SAVE_ROOT),
        Err(error) => {
            log::warn!("system SaveData mount failed (0x{error:08x}); using SD card save directory");
            (None, SWITCH_LEGACY_SAVE_ROOT)
        }
    };
    if let Some(save) = &system_save {
        migrate_legacy_saves(save);
    }
    let romfs = crate::horizon::RomFs::mount();
    let mounted = romfs.is_some();
    let data_root = if mounted && Path::new(SWITCH_ROMFS_DATA_ROOT).join("pac").is_dir() {
        SWITCH_ROMFS_DATA_ROOT
    } else {
        SWITCH_DATA_ROOT
    };
    let mut display = Display::new(1024, 768)?;
    log::info!("display and input initialized; opening GPU context");
    let context = gpu::context()?;
    let mut presenter = GpuPresenter::new(&context)?;

    let mut engine = create_switch_engine(Path::new(data_root), Path::new(save_root), &context)?;
    log::info!("engine created and entering main loop");
    let audio = Audio::new(&display.sdl().audio()?)?;
    engine.attach_audio(Box::new(audio));
    let started = Instant::now();
    let mut app_loop = AppLoop::new(started);
    let mut visibility = PointerVisibility::new(display.cursor_position());
    while !display.quit_requested() && !engine.lifecycle().is_terminal() {
        enable_emergency_escape(&mut engine);
        crate::dialogs::handle_engine_dialogs_with(&mut engine, &mut crate::dialogs::SwitchKeyboard);
        display.poll_events(&mut engine);
        match app_loop.pre_tick(
            &mut engine,
            display.suspended(),
            display.quit_requested(),
            Instant::now(),
        ) {
            LoopAction::Break => break,
            LoopAction::Sleep(duration) => {
                std::thread::sleep(duration);
                continue;
            }
            LoopAction::Tick => {}
        }

        engine.tick_realtime().map_err(|error| error.to_string())?;
        display.follow_engine_cursor(engine.cursor());
        let cursor = display.cursor_position();
        let visible = visibility.visible(
            engine.input_settings(),
            cursor,
            |code| engine.input_counter(i64::from(code)).unwrap_or(0),
            started.elapsed().as_millis() as u64,
        );
        let hand = yu_host::cursor::pointer_hand(engine.input_settings(), engine.last_frame(), cursor);
        if let Err(error) = presenter.present(&context, &engine, cursor, hand, visible) {
            log::warn!("present failed: {error}");
        }
        match app_loop.pace_after_present(presenter.requires_frame_pacing(), Instant::now()) {
            FramePace::Sleep(duration) => std::thread::sleep(duration),
            FramePace::Yield => std::thread::yield_now(),
        }
    }
    Ok(())
}
