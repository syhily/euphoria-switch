use std::path::Path;
use std::time::Duration;
use std::time::Instant;

use yu_engine::engine::Engine;
use yu_host::EmergencyEscape;
use yu_host::cursor::PointerVisibility;

use crate::SWITCH_DATA_ROOT;
use crate::SWITCH_LEGACY_SAVE_ROOT;
use crate::SWITCH_ROMFS_DATA_ROOT;
use crate::SWITCH_SAVE_ROOT;
use crate::app_flow::LoopAction;
use crate::app_flow::SplashGate;
use crate::audio::Audio;
use crate::display::Display;
use crate::dk_present::CursorArgs;
use crate::dk_present::CursorKind;
use crate::dk_present::DkPresenter;
use crate::host_fonts;
use crate::install_host_assets;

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

fn create_switch_engine(data_root: &Path, save_root: &Path) -> Result<Engine, String> {
    let config = yu_host::EngineFactoryConfig {
        font_bytes: host_fonts(),
        prefetch_mb: Some(64),
        asset_cache_mb: Some(128),
        yusub: crate::yusub_bytes(),
        prefer_cpu: true,
        font_fallback: false,
        host_fonts_only: true,
    };
    let engine = yu_host::create_engine_configured(data_root, save_root, yu_engine::host_clock::local_now(), &config)?;
    install_host_assets(engine.project())?;
    Ok(engine)
}

pub fn run() -> Result<(), String> {
    crate::horizon::install_exception_handler();

    #[cfg(feature = "gpu-probe")]
    DkPresenter::probe_start()?;
    let mut presenter = DkPresenter::new((1024, 768))?;
    #[cfg(feature = "gpu-probe")]
    presenter.probe_exact()?;
    let splash = crate::splash_surface().ok();
    if let Some(surface) = splash.as_ref()
        && let Err(error) = presenter.present(surface, None, true)
    {
        log::warn!("splash present failed: {error}");
    }
    let mut splash_gate = SplashGate::new(splash.is_some());
    log::info!("deko3d presenter initialized and splash presented");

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
    let mut display = Display::new(1280, 720)?;
    let mut engine = create_switch_engine(Path::new(data_root), Path::new(save_root))?;
    let vp = engine.viewport();
    log::info!(
        "engine created (viewport {}x{}); entering main loop",
        vp.width,
        vp.height
    );

    let audio = Audio::new()?;
    engine.attach_audio(Box::new(audio));
    let started = Instant::now();
    let mut emergency_escape = EmergencyEscape::new();
    let mut visibility = PointerVisibility::new(display.cursor_position());
    while !display.quit_requested() && !engine.lifecycle().is_terminal() {
        crate::dialogs::handle_engine_dialogs_with(&mut engine, &mut crate::dialogs::SwitchKeyboard);
        display.poll_events(&mut engine);
        emergency_escape.sync(&mut engine);
        match crate::app_flow::pre_tick(&mut engine, display.suspended(), display.quit_requested()) {
            LoopAction::Break => {
                emergency_escape.finish(&mut engine);
                break;
            }
            LoopAction::Sleep(duration) => {
                std::thread::sleep(duration);
                continue;
            }
            LoopAction::Tick => {}
        }

        let frame_out = engine.tick_realtime().map_err(|error| error.to_string())?;
        emergency_escape.sync(&mut engine);
        display.follow_engine_cursor(engine.cursor());
        let cursor = display.cursor_position();
        let visible = visibility.visible(
            engine.input_settings(),
            cursor,
            |code| engine.input_counter(i64::from(code)).unwrap_or(0),
            started.elapsed().as_millis() as u64,
        );
        let hand = yu_host::cursor::pointer_hand(engine.input_settings(), engine.last_frame(), cursor);
        let overlay = visible.then_some(CursorArgs {
            kind: if hand { CursorKind::Hand } else { CursorKind::Arrow },
            x: cursor.0,
            y: cursor.1,
        });
        let was_holding_splash = splash_gate.holding();
        let holding_splash = splash_gate.observe(engine.last_surface.as_deref());
        let mut presented_now = false;
        if holding_splash {
            if let Some(splash) = splash.as_ref()
                && let Err(error) = presenter.present(splash, None, false)
            {
                log::warn!("splash present failed: {error}");
                splash_gate.force_release();
            }
        } else if let Some(surface) = engine.last_surface.as_deref() {
            let scene_changed = frame_out.report.rendered || was_holding_splash;
            match presenter.present(surface, overlay, scene_changed) {
                Ok(written) => presented_now = written,
                Err(error) => log::warn!("present failed: {error}"),
            }
        }
        if !presented_now {
            std::thread::sleep(Duration::from_millis(1));
        }
    }
    emergency_escape.finish(&mut engine);
    Ok(())
}
