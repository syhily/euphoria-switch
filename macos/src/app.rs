use std::fs;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use flate2::read::ZlibDecoder;
use yu_engine::SCRIPT_KEY;
use yu_engine::engine::Backend;
use yu_engine::engine::Engine;
use yu_engine::engine::EngineOptions;
use yu_engine::engine::FontChoice;
use yu_engine::patch::PatchSelection;
use yu_engine::project::Project;
use yu_format::Codec;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

use crate::audio::MacAudio;
use crate::input;
use crate::paths::GAME_TITLE;
use crate::paths::HostDirs;
use crate::paths::LaunchOptions;
use crate::paths::application_support_dir;
use crate::paths::is_game_data_dir;
use crate::present::MetalPresenter;
use crate::window::MacWindow;
use crate::window::RawInputEvent;
use crate::window::WINDOW_TITLE;
use crate::window::mouse_button_name;

include!(concat!(env!("OUT_DIR"), "/embedded_assets.rs"));

const EMBEDDED_FONTS_Z: [&[u8]; 3] = [MISANS_Z, OPPOSANS_Z, OPPOSERIF_Z];

#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    pub launch: LaunchOptions,
    pub self_test_frames: Option<u32>,
    pub screenshot: Option<PathBuf>,
    pub visual_audit: Option<PathBuf>,
}

pub fn run(options: RunOptions) -> Result<(), String> {
    let mut dirs = match HostDirs::resolve(&options.launch) {
        Ok(dirs) => dirs,
        Err(error) => {
            report_startup_error(&error);
            let prompt_window = MacWindow::create(GAME_TITLE, 1024, 768);
            prompt_window.present_alert(GAME_TITLE, &error);
            return Err(error);
        }
    };
    if !is_game_data_dir(&dirs.data_root) {
        let prompt_window = MacWindow::create(GAME_TITLE, 1024, 768);
        prompt_window.present_alert(
            "Game Data Required",
            &format!(
                "Bundled game data was not found at {}.\n\nChoose the folder containing the game's pac directory on the next screen (or cancel to quit).",
                dirs.data_root.display()
            ),
        );
        let mut chosen = None;
        for _ in 0..3 {
            if let Some(dir) = prompt_window.pick_game_data_dir() {
                chosen = Some(dir);
                break;
            }
        }
        let Some(data_root) = chosen else {
            let error = format!(
                "game data was not found or selected; launch with --data <dir> or place game data in {}",
                application_support_dir().join("game").display()
            );
            report_startup_error(&error);
            return Err(error);
        };
        dirs = dirs.with_data_root(data_root);
    }

    fs::create_dir_all(&dirs.support_dir).map_err(|e| format!("create {} failed: {e}", dirs.support_dir.display()))?;
    fs::create_dir_all(&dirs.save_dir).map_err(|e| format!("create {} failed: {e}", dirs.save_dir.display()))?;
    let _ = fs::remove_file(dirs.support_dir.join("error.txt"));
    write_boot_marker(&dirs, "01 directories ready");

    let mut window = MacWindow::create(WINDOW_TITLE, 1024, 768);
    window.set_title(WINDOW_TITLE);
    write_boot_marker(&dirs, "02 NSWindow created");

    let mut ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::METAL),
        ..DeviceOptions::default()
    })
    .map_err(|error| format!("Metal adapter/device init failed: {error}"))?;
    ctx.text_storage = false;
    let metallib_dir = crate::paths::bundle_resources_dir().map(|r| r.join("metallib"));
    if let Some(dir) = metallib_dir.filter(|p| p.is_dir()) {
        log::info!("using precompiled Metal shader libraries from {}", dir.display());
        ctx.metallib_dir = Some(dir);
    }
    log::info!("Metal adapter: {}", ctx.adapter_info.name);
    write_boot_marker(&dirs, "03 Metal device created");

    let mut presenter = MetalPresenter::new(&ctx, window.content_view_ptr(), window.backing_size())?;
    write_boot_marker(&dirs, "04 Metal surface configured");

    let mut engine = match build_engine(&dirs, &ctx) {
        Ok(engine) => engine,
        Err(error) => {
            report_startup_error(&error);
            if options.self_test_frames.is_none() {
                window.present_alert(GAME_TITLE, &error);
            }
            return Err(error);
        }
    };
    window.set_title(WINDOW_TITLE);
    {
        let normal = decompress_z(POINTER_NORMAL_Z).ok();
        let click = decompress_z(POINTER_CLICK_Z).ok();
        if normal.is_none() || click.is_none() {
            log::warn!("failed to decompress embedded pointer cursors");
        }
        window.install_builtin_cursors(normal.as_deref(), click.as_deref());
    }
    if let Err(error) = yu_host::create::prewarm_engine_assets(&mut engine) {
        log::warn!("asset prewarm failed: {error}");
    }

    match MacAudio::new() {
        Ok(audio) => {
            let audio = Box::new(audio);
            engine.attach_audio(audio);
        }
        Err(error) => log::warn!("audio init failed, continuing without audio output: {error}"),
    }
    write_boot_marker(&dirs, "05 engine and audio ready");

    if let Some(dir) = options.visual_audit.as_deref() {
        let result = crate::visual_audit::run_visual_audit(&mut window, &ctx, &mut presenter, &mut engine, dir);
        if let Err(error) = &result {
            let _ = fs::write(dirs.support_dir.join("error.txt"), error);
        } else {
            write_boot_marker(&dirs, "99 visual-audit clean exit");
        }
        return result;
    }

    if let Some(frames) = options.self_test_frames {
        let result = run_self_test(
            &mut window,
            &ctx,
            &mut presenter,
            &mut engine,
            frames,
            options.screenshot.as_deref(),
        );
        if let Err(error) = &result {
            let _ = fs::write(dirs.support_dir.join("error.txt"), error);
        } else {
            write_boot_marker(&dirs, "99 self-test clean exit");
        }
        return result;
    }

    let frame_interval = Duration::from_micros(16_666);
    let mut next_frame = Instant::now();
    let mut input_state = new_host_input_state();
    let mut visibility = yu_host::cursor::PointerVisibility::new((512, 384));
    let mut sync = WindowSync::default();
    let started = Instant::now();

    INPUT_RELEASE_HOOK.with(|h| *h.borrow_mut() = Some(std::ptr::from_mut(&mut input_state)));
    let _hook_guard = HookGuard;

    while !input_state.quit {
        handle_engine_dialogs(&window, &mut engine);

        for event in window.poll_events() {
            apply_raw_event(&event, &mut window, &mut engine, &mut input_state);
        }
        if input_state.quit {
            if engine.lifecycle().is_terminal() {
                break;
            }
            engine.request_window_close();
            input_state.quit = false;
            input_state.release_all_held(&mut engine);
        }

        handle_dock_reopen(&window, &mut engine);
        input_state.flush(&mut engine);

        let host_min = window.is_minimized();
        let want_bg = engine.background_exec_enabled();
        let foreground = window.is_foreground();
        if sync.background_exec != want_bg || sync.last_foreground != Some(foreground) {
            sync.background_exec = want_bg;
            sync.last_foreground = Some(foreground);
            engine.set_window_host_state(
                0,
                yu_gfx::WindowHostState {
                    active: Some(foreground),
                    ..Default::default()
                },
            );
        }
        let pause_engine = (host_min || !foreground) && !want_bg;
        if sync.engine_paused && !pause_engine {
            engine.reset_realtime_clock();
        }
        sync.engine_paused = pause_engine;

        if pause_engine {
            std::thread::sleep(Duration::from_millis(20));
            sync_window_with_engine(&mut window, &mut engine, &mut sync);
            continue;
        }

        engine
            .tick_realtime()
            .map_err(|error| format!("engine tick failed: {error}"))?;
        if window.cursor_in_client() && input_state.last_sent_cursor.is_some_and(|sent| sent != engine.cursor()) {
            let ec = engine.cursor();
            input_state.cursor = ec;
            input_state.last_sent_cursor = Some(ec);
            let viewport = engine.viewport();
            window.warp_cursor_to_game(ec.0, ec.1, viewport.width, viewport.height);
        }

        let lifecycle = engine.lifecycle();
        if lifecycle.restart() {
            log::info!("engine requested restart");
            engine
                .restart()
                .map_err(|error| format!("engine restart failed: {error}"))?;
            presenter.reset_bindings();
            input_state.reset_held(&mut engine);
            next_frame = Instant::now();
            continue;
        } else if lifecycle.is_terminal() {
            log::info!("engine reached terminal lifecycle: {lifecycle:?}");
            break;
        }

        sync_window_with_engine(&mut window, &mut engine, &mut sync);

        let now_ms = started.elapsed().as_millis() as u64;
        let cursor = engine.cursor();
        let visible = visibility.visible(
            engine.input_settings(),
            cursor,
            |code| engine.input_counter(i64::from(code)).unwrap_or(0),
            now_ms,
        );
        let (kind, asset, _hx) = {
            let (k, a, h) = engine.mouse_cursor_command();
            (k, a, h.0)
        };
        if kind != sync.cursor_kind || asset != sync.cursor_asset {
            sync.cursor_kind = kind;
            sync.cursor_asset = asset;
            sync.cursor_custom = engine.custom_cursor_snapshot();
        }
        let left_down = input_state.key_states.get("MOUSE_L").copied().unwrap_or(false);
        let hand_hover = cursor_over_button(&engine, cursor);
        let click_state = left_down
            || hand_hover
            || kind == 11
            || yu_host::cursor::pointer_hand(engine.input_settings(), engine.last_frame(), cursor);
        window.update_cursor(visible, kind, sync.cursor_custom.as_ref(), click_state);

        if !window.is_minimized() {
            let (bw, bh) = window.backing_size();
            presenter.resize(&ctx.device, bw, bh);
            if let Err(error) = presenter.present(&ctx, &engine) {
                log::warn!("present failed: {error}");
            }
        }

        next_frame += frame_interval;
        let now = Instant::now();
        if next_frame > now {
            std::thread::sleep((next_frame - now).min(Duration::from_millis(8)));
        } else {
            next_frame = now;
        }
    }

    window.force_cursor_visible();
    write_boot_marker(&dirs, "99 clean exit");
    Ok(())
}

#[derive(Default)]
struct WindowSync {
    last_tray_enabled: bool,
    tray_icon_cache: Option<(Vec<u8>, Vec<u8>)>,
    engine_paused: bool,
    background_exec: bool,
    last_foreground: Option<bool>,
    cursor_kind: i64,
    cursor_asset: Vec<u8>,
    cursor_custom: Option<(u32, u32, Vec<u8>, u32, u32)>,
}

thread_local! {
    static DOCK_REOPEN_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

fn handle_dock_reopen(window: &MacWindow, engine: &mut Engine) {
    let requested = DOCK_REOPEN_PENDING.with(|cell| cell.replace(false));
    if !requested {
        return;
    }
    let tray_enabled = engine.tray_state().is_some_and(|t| t.enabled);
    if tray_enabled {
        restore_from_tray_direct(engine);
        window.restore_from_minimize();
    } else if window.is_minimized() {
        window.restore_from_minimize();
    } else {
        window.focus_window();
    }
}

fn sync_window_with_engine(window: &mut MacWindow, engine: &mut Engine, sync: &mut WindowSync) {
    let req = yu_host::window_sync::take_main_window_requests(engine);
    if let Some(mode) = req.minimize {
        window.apply_minimize_mode(mode);
        if mode != 0 {
            input_release_hook(engine);
        }
    }
    if let Some(max) = req.maximize {
        window.set_maximized(max);
    }
    let logical = (engine.viewport().width.max(1), engine.viewport().height.max(1));
    if let Some((w, h)) = yu_host::window_sync::resolve_client_resize(
        req.resize,
        yu_host::window_sync::WindowResizeContext {
            current: window.client_size(),
            logical,
            fullscreen: window.fullscreen_flag(),
            maximized: window.is_maximized(),
        },
    ) {
        window.set_client_size(w, h);
    }
    if let Some((x, y)) = req.pos {
        window.move_to(x, y);
    }
    if req.focus {
        window.focus_window();
    }
    if let Some((count, timeout)) = req.flash {
        window.flash_window(count, timeout);
    }

    let win_state = engine
        .last_frame()
        .and_then(|f| f.windows.iter().find(|w| w.number == 0).cloned())
        .or_else(|| engine.main_window_state());

    if let Some(ws) = &win_state {
        let host_min = window.is_minimized();
        if (ws.fullscreen != 0) != window.fullscreen_flag() {
            window.set_fullscreen(ws.fullscreen != 0);
        }
        yu_host::window_sync::report_host_window_state(
            engine,
            yu_host::window_sync::HostStateSnapshot {
                minimized: host_min,
                maximized: window.is_maximized(),
                active: window.is_foreground(),
                client_size: window.client_size(),
                pos: window.outer_pos(),
            },
        );
    }

    let desired_title = yu_host::tray::window_title_for(engine, WINDOW_TITLE);
    if window.window_title() != desired_title {
        window.set_title(&desired_title);
    }

    let tray = engine.tray_state().unwrap_or_default();
    let menu_root = yu_host::tray::menu_root(&tray.menu_id);
    if tray.enabled {
        let items = engine.menu_items_for(&menu_root);
        let icon_key = tray.icon_id.clone();
        let need_icon = match &sync.tray_icon_cache {
            None => true,
            Some((cached_key, _)) if !icon_key.is_empty() => *cached_key != icon_key,
            _ => false,
        };
        if need_icon {
            let png = load_tray_icon_png(engine, &icon_key);
            if !png.is_empty() {
                sync.tray_icon_cache = Some((icon_key, png));
            }
        }
        let icon_bytes = sync.tray_icon_cache.as_ref().map(|(_, b)| b.as_slice());
        let tip = yu_host::dialog::decode_dialog_text(
            Codec::Cp932,
            engine.text_tunnel().as_ref(),
            &tray.name,
            b"script-text",
        );
        window.sync_tray(true, &tip, &items, &|id| engine.menu_items_for(id), icon_bytes);
    } else if sync.last_tray_enabled {
        window.sync_tray(false, "", &[], &|_| Vec::new(), None);
    }
    sync.last_tray_enabled = tray.enabled;

    for (menu_id, _context) in engine.take_menu_popup_requests() {
        let root = menu_id
            .filter(|m| !m.is_empty())
            .map_or_else(|| menu_root.clone(), |m| yu_host::tray::menu_root(&m));
        show_engine_menu(window, engine, &root);
    }

    for code in window.take_tray_menu_codes() {
        if code > 0 {
            engine.set_menu_code(code);
        }
    }
}

fn show_engine_menu(window: &mut MacWindow, engine: &mut Engine, root_id: &[u8]) {
    let root = yu_host::tray::menu_root(root_id);
    let items = engine.menu_items_for(&root);
    if items.is_empty() {
        return;
    }
    if let Some(code) = window.show_engine_menu(&root, &items, |id| engine.menu_items_for(id))
        && code > 0
    {
        engine.set_menu_code(code);
    }
}

fn restore_from_tray_direct(engine: &mut Engine) {
    yu_host::tray::restore_from_tray(engine);
}
fn load_tray_icon_png(engine: &Engine, icon_id: &[u8]) -> Vec<u8> {
    yu_host::tray::tray_icon_surface(engine, icon_id)
        .and_then(|surface| yu_render::core::png::png_bytes(&surface).ok())
        .unwrap_or_default()
}

fn handle_engine_dialogs(window: &MacWindow, engine: &mut Engine) {
    if engine.pending_dialogs().is_empty() {
        return;
    }
    let tunnel = engine.text_tunnel();
    while let Some(request) = engine.pending_dialogs().first().cloned() {
        let answer = window.present_dialog_with_tunnel(&request, tunnel.as_ref());
        let mut text_bytes = answer
            .text
            .as_deref()
            .and_then(|t| request.codec.encode(t, b"dialog-answer").ok());
        if request.requires_text() && text_bytes.is_none() {
            text_bytes = Some(Vec::new());
        }
        if let Err(error) = engine.answer_dialog(request.id, answer.button, text_bytes.as_deref()) {
            log::warn!("answer_dialog failed: {error}");
            break;
        }
    }
}

fn decompress_z(bytes: &[u8]) -> Result<Vec<u8>, String> {
    let mut dec = ZlibDecoder::new(bytes);
    let mut out = Vec::new();
    dec.read_to_end(&mut out)
        .map_err(|e| format!("zlib decompress failed: {e}"))?;
    Ok(out)
}

pub fn embedded_font_bytes() -> Result<Vec<Arc<Vec<u8>>>, String> {
    EMBEDDED_FONTS_Z.iter().map(|z| decompress_z(z).map(Arc::new)).collect()
}

fn build_engine(dirs: &HostDirs, ctx: &GpuContext) -> Result<Engine, String> {
    let mut project = Project::discover(&dirs.data_root, None).map_err(|error| format!("project discover: {error}"))?;
    project.clear_update_packs();

    for (rel, z) in ASSETS {
        let bytes = decompress_z(z)?;
        let key = rel.replace('/', "\\");
        project
            .overlay()
            .insert(key.as_bytes(), bytes)
            .map_err(|d| format!("overlay insert {rel} failed: {d}"))?;
    }
    let sjis_bytes = decompress_z(SJIS_EXT_Z)?;
    project
        .overlay()
        .insert(b"sjis_ext.bin", sjis_bytes)
        .map_err(|d| format!("overlay insert sjis_ext.bin failed: {d}"))?;

    let fonts = embedded_font_bytes()?;
    if fonts.len() != 3 {
        return Err(format!("expected 3 embedded fonts, decoded {}", fonts.len()));
    }

    let localized_scripts = dirs.data_root.join("ysbin").is_dir();
    let patch = PatchSelection::parse(if localized_scripts { "gbk" } else { "tunnel" })?;
    let font = FontChoice::HostFont(0);

    let subtitle_files: Vec<(Vec<u8>, Vec<u8>)> = SUBTITLES
        .iter()
        .map(|(rel, z)| {
            let name = rel.as_bytes().to_vec();
            Ok((name, decompress_z(z)?))
        })
        .collect::<Result<Vec<_>, String>>()?;
    let subtitle_refs: Vec<(&[u8], &[u8])> = subtitle_files
        .iter()
        .map(|(n, b)| (n.as_slice(), b.as_slice()))
        .collect();
    let subtitle_store = yu_engine::subtitles::SubtitleStore::from_files(subtitle_refs);
    if let Some(store) = &subtitle_store {
        log::info!(
            "[subtitles] loaded {} embedded subtitle tracks",
            store.track_names().len()
        );
    }

    let translate_bytes = decompress_z(TRANSLATE_JSON_Z)?;
    let sys_root = dirs.data_root.clone();
    let mut tuning = yu_render::core::RenderTuning {
        prefetch: true,
        prefetch_mb: 192,
        asset_cache_mb: 384,
        snapshot_defer: true,
        ..Default::default()
    };
    tuning.font_fallback = true;

    let options = EngineOptions {
        backend: Backend::Wgpu,
        gpu_backend: yu_render::wgpu::GpuBackend::Auto,
        gpu_context: Some(ctx.clone()),
        font_bytes: fonts,
        font,
        font_lock: false,
        host_fonts_only: true,
        warm_text: true,
        save_root: Some(dirs.save_dir.clone()),
        path_overrides: yu_engine::host_paths::HostPathOverrides {
            system_path: Some(sys_root.clone()),
            appdata_path: Some(dirs.save_dir.clone()),
            personal_path: Some(sys_root),
            project_path: None,
        },
        math3d_position_scale: Some(1.28),
        movie_backend: yu_model::event::MovieBackend::Builtin,
        patch,
        script_key: Some(SCRIPT_KEY),
        translate: None,
        translate_bytes: Some(translate_bytes),
        subtitle_store,
        local_time: yu_engine::host_clock::local_now(),
        true_names: dirs.true_names,
        tuning,
        ..EngineOptions::default()
    };

    Engine::new(project, options).map_err(|error| format!("engine init: {error}"))
}

fn report_startup_error(message: &str) {
    let support = application_support_dir();
    let _ = fs::create_dir_all(&support);
    let _ = fs::write(support.join("error.txt"), format!("{message}\n"));
}

fn write_boot_marker(dirs: &HostDirs, stage: &str) {
    let _ = fs::create_dir_all(&dirs.support_dir);
    let _ = fs::write(dirs.support_dir.join("boot.txt"), format!("{stage}\n"));
}

type HostInputState = yu_host::input::HostInputBuffer;

fn new_host_input_state() -> HostInputState {
    HostInputState::new((512, 384))
}

thread_local! {
    static INPUT_RELEASE_HOOK: std::cell::RefCell<Option<*mut HostInputState>> = const { std::cell::RefCell::new(None) };
}

fn input_release_hook(engine: &mut Engine) {
    INPUT_RELEASE_HOOK.with(|h| {
        if let Some(ptr) = *h.borrow() {
            // SAFETY: pointer refers to the live HostInputState on this thread, registered for the run loop duration.
            unsafe { (*ptr).release_all_held(engine) };
        }
    });
}

struct HookGuard;

impl Drop for HookGuard {
    fn drop(&mut self) {
        INPUT_RELEASE_HOOK.with(|h| *h.borrow_mut() = None);
    }
}

fn apply_raw_event(event: &RawInputEvent, window: &mut MacWindow, engine: &mut Engine, state: &mut HostInputState) {
    match event {
        RawInputEvent::Quit => {
            state.quit = true;
        }
        RawInputEvent::FocusLost => state.release_all_held(engine),
        RawInputEvent::FocusGained => {}
        RawInputEvent::HostMinimizeButton => {
            engine.request_window_minimize();
        }
        RawInputEvent::HostZoomToggle => {
            window.apply_toggle_maximize();
        }
        RawInputEvent::ResetWindowSize => {
            window.reset_to_default_size();
            let (w, h) = window.client_size();
            engine.set_window_host_state(
                0,
                yu_gfx::WindowHostState {
                    client_size: Some(yu_gfx::SizeU32 { width: w, height: h }),
                    ..Default::default()
                },
            );
        }
        RawInputEvent::MinimizedChanged(min) => {
            if !*min {
                engine.set_window_host_state(
                    0,
                    yu_gfx::WindowHostState {
                        minimized: Some(false),
                        ..Default::default()
                    },
                );
                if engine.tray_state().is_some_and(|t| t.enabled) {
                    restore_from_tray_direct(engine);
                }
            } else {
                engine.set_window_host_state(
                    0,
                    yu_gfx::WindowHostState {
                        minimized: Some(true),
                        ..Default::default()
                    },
                );
            }
        }
        RawInputEvent::FullscreenChanged(fullscreen) => {
            engine.set_window_host_state(
                0,
                yu_gfx::WindowHostState {
                    fullscreen: Some(i64::from(*fullscreen)),
                    ..Default::default()
                },
            );
        }
        RawInputEvent::ReopenRequested => {
            DOCK_REOPEN_PENDING.with(|cell| cell.set(true));
        }
        RawInputEvent::TrayMenuCommand(code) => {
            if *code > 0 {
                engine.set_menu_code(*code);
            }
        }
        RawInputEvent::FullscreenToggle => window.toggle_fullscreen(),
        RawInputEvent::Key { keycode, down, repeat } => {
            if *keycode == input::vk::COMMAND {
                if *down {
                    state.release_all_held(engine);
                }
                return;
            }
            if let Some(name) = input::button_name_for_keycode(*keycode) {
                state.press_key_filtered(&name, *down, *repeat);
            }
        }
        RawInputEvent::MouseMoved { point } => {
            if !window.cursor_in_client() {
                state.last_sent_cursor = Some(state.cursor);
                return;
            }
            let (vw, vh) = window.view_size_points();
            let viewport = engine.viewport();
            if let Some(pos) =
                input::window_point_to_game(point.x, point.y_from_top, vw, vh, viewport.width, viewport.height)
            {
                state.set_cursor(pos);
            }
        }
        RawInputEvent::MouseButton {
            button_number,
            down,
            point,
        } => {
            let (vw, vh) = window.view_size_points();
            let viewport = engine.viewport();
            if let Some(pos) =
                input::window_point_to_game(point.x, point.y_from_top, vw, vh, viewport.width, viewport.height)
            {
                state.set_cursor(pos);
            }
            let name = mouse_button_name(*button_number);
            state.update_key_state(name, *down);
        }
        RawInputEvent::Scroll { delta_y } => {
            let count = (*delta_y).abs().round().clamp(1.0, 6.0) as usize;
            state.queue_scroll(*delta_y > 0.0, count);
        }
    }
}

fn cursor_over_button(engine: &Engine, cursor: (i64, i64)) -> bool {
    let Some(frame) = engine.last_frame() else {
        return false;
    };
    let Some(gfx) = engine.gfx_state() else {
        return false;
    };
    for layer in frame.layers.iter().rev() {
        if !layer.visible || layer.alpha == 0 || layer.status != yu_engine::LayerStatus::Executable {
            continue;
        }
        let raw_id = layer.id.as_bytes();
        let is_btn =
            raw_id.windows(4).any(|w| w == b"/BT.") && !raw_id.windows(b"/BT.MASK".len()).any(|w| w == b"/BT.MASK");
        if !is_btn {
            continue;
        }
        let size = layer.image_size().or_else(|| match &layer.texture {
            yu_gfx::TextureRef::Asset(key) => gfx.asset_size(key),
            _ => None,
        });
        if yu_host::cursor::rect_contains(
            size,
            layer.transform.x,
            layer.transform.y,
            layer.affine_scale(),
            layer.clip,
            cursor,
        ) {
            return true;
        }
    }
    false
}

fn run_self_test(
    window: &mut MacWindow,
    ctx: &GpuContext,
    presenter: &mut MetalPresenter,
    engine: &mut Engine,
    frames: u32,
    screenshot: Option<&Path>,
) -> Result<(), String> {
    let interval = Duration::from_micros(16_666);
    let mut next_frame = Instant::now();
    let target_path = screenshot.map(Path::to_path_buf);
    let mut last_width = 0u32;
    let mut last_height = 0u32;

    let max_frames = if target_path.is_some() {
        frames.saturating_add(600).max(600)
    } else {
        frames
    };
    let mut sync = WindowSync::default();
    let mut i = 0u32;
    while i < max_frames {
        window.pump_once();
        engine
            .tick()
            .map_err(|error| format!("self-test tick {i} failed: {error}"))?;
        sync_window_with_engine(window, engine, &mut sync);
        if i % 5 == 0 || i + 1 == max_frames {
            let (bw, bh) = window.backing_size();
            presenter.resize(&ctx.device, bw, bh);
            presenter.present(ctx, engine)?;
        }

        if i + 1 >= frames
            && let (Some(path), Some((_, width, height, texture))) = (
                target_path.as_ref(),
                engine.wgpu_renderer().and_then(|r| r.screen_target()),
            )
        {
            let rgba = yu_render::wgpu::readback::dump_texture(ctx, texture, width, height)
                .map_err(|error| format!("read GPU screen target: {error}"))?;
            let non_black = rgba
                .as_chunks::<4>()
                .0
                .iter()
                .filter(|px| px[0] > 8 || px[1] > 8 || px[2] > 8)
                .count();
            last_width = width;
            last_height = height;
            if non_black > 0 {
                let surface = yu_render::core::Surface { width, height, rgba };
                yu_render::core::png::write_png(path, &surface)
                    .map_err(|error| format!("write self-test screenshot {}: {error}", path.display()))?;
                println!(
                    "self-test screen_target: frame={} size={}x{} non_black_px={} layers={} png={}",
                    i + 1,
                    width,
                    height,
                    non_black,
                    engine.last_report().layers,
                    path.display()
                );
                return Ok(());
            }
        }

        next_frame += interval;
        let now = Instant::now();
        if next_frame > now {
            std::thread::sleep((next_frame - now).min(Duration::from_millis(2)));
        } else {
            next_frame = now;
        }
        i += 1;
    }

    if let Some(path) = target_path {
        return Err(format!(
            "GPU screen target remained entirely black through frame {max_frames} (last size {last_width}x{last_height}); see {}",
            path.display()
        ));
    }
    println!(
        "self-test ok: frames={} (Metal pipeline presented without error)",
        frames
    );
    Ok(())
}
