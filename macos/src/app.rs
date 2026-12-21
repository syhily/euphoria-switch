use std::collections::BTreeMap;
use std::collections::VecDeque;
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
    window.set_window_title(WINDOW_TITLE);
    write_boot_marker(&dirs, "02 NSWindow created");

    let mut ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::METAL),
        ..DeviceOptions::default()
    })
    .map_err(|error| format!("Metal adapter/device init failed: {error}"))?;
    ctx.text_storage = false;
    let metallib_dir = std::env::var_os("EUPHORIA_MACOS_METALLIB_DIR")
        .map(PathBuf::from)
        .or_else(|| crate::paths::bundle_resources_dir().map(|r| r.join("metallib")));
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
    window.set_window_title(WINDOW_TITLE);
    {
        let normal = decompress_z(POINTER_NORMAL_Z).ok();
        let click = decompress_z(POINTER_CLICK_Z).ok();
        if normal.is_none() || click.is_none() {
            log::warn!("failed to decompress embedded pointer cursors");
        }
        window.install_builtin_cursors(normal.as_deref(), click.as_deref());
    }
    prewarm_sound(&mut engine);
    prewarm_ui_assets(&mut engine);

    match MacAudio::new() {
        Ok(audio) => {
            let audio = Box::new(audio);
            engine.attach_audio(audio);
        }
        Err(error) => log::warn!("audio init failed, continuing without audio output: {error}"),
    }
    write_boot_marker(&dirs, "05 engine and audio ready");

    if let Some(dir) = options.visual_audit.as_deref() {
        let result = crate::visual_audit::run_visual_audit(
            &mut window,
            &ctx,
            &mut presenter,
            &mut engine,
            dir,
        );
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
    let mut input_state = HostInputState::default();
    let mut visibility = yu_host::cursor::PointerVisibility::new((512, 384));
    let mut sync = WindowSync::default();
    let started = Instant::now();

    INPUT_RELEASE_HOOK.with(|h| *h.borrow_mut() = Some(&mut input_state as *mut HostInputState));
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
        let click_state = left_down || hand_hover || kind == 11 || yu_host::cursor::pointer_hand(engine.input_settings(), engine.last_frame(), cursor);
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

struct WindowSync {
    last_tray_enabled: bool,
    last_tray_menu_sig: Vec<(Vec<u8>, i64, bool, bool, bool, bool)>,
    tray_icon_cache: Option<(Vec<u8>, Vec<u8>)>,
    last_client_size: (u32, u32),
    last_pos: (i64, i64),
    engine_paused: bool,
    background_exec: bool,
    last_foreground: Option<bool>,
    cursor_kind: i64,
    cursor_asset: Vec<u8>,
    cursor_custom: Option<(u32, u32, Vec<u8>, u32, u32)>,
}

impl Default for WindowSync {
    fn default() -> Self {
        Self {
            last_tray_enabled: false,
            last_tray_menu_sig: Vec::new(),
            tray_icon_cache: None,
            last_client_size: (1024, 768),
            last_pos: (0, 0),
            engine_paused: false,
            background_exec: false,
            last_foreground: None,
            cursor_kind: 0,
            cursor_asset: Vec::new(),
            cursor_custom: None,
        }
    }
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
    let (min_req, max_req, resize_req, pos_req, focus_req, flash_req) = engine
        .take_window_host_requests()
        .into_iter()
        .find(|w| w.number == 0)
        .map_or((None, None, None, None, false, None), |w| {
            (w.minimize_req, w.maximize_req, w.client_resize_req, w.pos_req, w.focus_req, w.flash_req)
        });

    if let Some(mode) = min_req {
        window.apply_minimize_mode(mode);
        if mode != 0 {
            input_release_hook(engine);
        }
    }
    if let Some(max) = max_req {
        window.set_maximized(max);
    }
    if let Some((cw, ch)) = resize_req
        && let (Some(w), Some(h)) = (cw, ch)
        && (w != window.client_size().0 || h != window.client_size().1)
        && !window.fullscreen_flag()
    {
        window.set_client_size(w, h);
    }
    if let Some((x, y)) = pos_req {
        window.move_to(x, y);
    }
    if focus_req {
        window.focus_window();
    }
    if let Some((count, timeout)) = flash_req {
        window.flash_window(count, timeout);
    }

    let win_state = engine
        .last_frame()
        .and_then(|f| f.windows.iter().find(|w| w.number == 0).cloned())
        .or_else(|| engine.main_window_state());

    if let Some(ws) = &win_state {
        let host_min = window.is_minimized();
        if host_min != engine.gfx_state().is_some_and(|g| g.windows().get(&0).is_some_and(|w| w.minimized)) {
            engine.set_window_host_state(
                0,
                yu_gfx::WindowHostState {
                    minimized: Some(host_min),
                    ..Default::default()
                },
            );
        }

        if (ws.fullscreen != 0) != window.fullscreen_flag() {
            window.set_fullscreen(ws.fullscreen != 0);
        }

        let cw = window.client_size();
        let real_pos = window.outer_pos();
        let real_max = window.is_maximized();
        let real_foreground = window.is_foreground();

        let mut hs = yu_gfx::WindowHostState {
            minimized: Some(host_min),
            maximized: Some(real_max),
            fullscreen: None,
            caption: None,
            active: Some(real_foreground),
            client_size: Some(yu_gfx::SizeU32 { width: cw.0, height: cw.1 }),
            pos: Some(real_pos),
        };
        if sync.last_client_size != cw || sync.last_pos != real_pos || sync.last_tray_enabled != engine.tray_state().is_some_and(|t| t.enabled) {
            engine.set_window_host_state(0, hs);
            sync.last_client_size = cw;
            sync.last_pos = real_pos;
        } else {
            hs.client_size = None;
            hs.pos = None;
            engine.set_window_host_state(0, hs);
        }

        if real_max != ws.maximized {
            engine.set_window_host_state(
                0,
                yu_gfx::WindowHostState {
                    maximized: Some(real_max),
                    ..Default::default()
                },
            );
        }
    }

    let camouflage_active = engine
        .gfx_state()
        .is_some_and(|g| g.layer(&yu_gfx::LayerId::new(b":/W0/CAMOUFLAGE")).is_some());
    if camouflage_active {
        let cap = engine
            .last_frame()
            .and_then(|f| f.windows.iter().find(|w| w.number == 0))
            .map(|w| decode_script_text(&w.caption, engine.text_tunnel().as_ref()))
            .unwrap_or_default();
        if !cap.is_empty() && window.window_title() != cap {
            window.set_title(&cap);
        }
    } else if window.window_title() != WINDOW_TITLE {
        window.set_title(WINDOW_TITLE);
    }

    let tray = engine.tray_state().unwrap_or_default();
    let menu_root = if tray.menu_id.is_empty() {
        b"MIN/".to_vec()
    } else {
        tray.menu_id.clone()
    };
    let items = if tray.enabled {
        engine.menu_items_for(&menu_root)
    } else {
        Vec::new()
    };
    let sig: Vec<(Vec<u8>, i64, bool, bool, bool, bool)> = items
        .iter()
        .map(|i| (i.id.clone(), i.code, i.enabled, i.check, i.is_separator, i.has_children))
        .collect();

    if tray.enabled {
        let icon_key = tray.icon_id.clone();
        let need_icon = match &sync.tray_icon_cache {
            None => true,
            Some((cached_key, _)) if !icon_key.is_empty() => *cached_key != icon_key,
            _ => false,
        };
        if need_icon {
            let png = load_tray_icon_png(engine, &icon_key);
            if !png.is_empty() {
                sync.tray_icon_cache = Some((icon_key.clone(), png));
            }
        }
        let icon_bytes = sync.tray_icon_cache.as_ref().map(|(_, b)| b.as_slice());
        let tip = decode_script_text(&tray.name, engine.text_tunnel().as_ref());
        let _menu_changed = sig != sync.last_tray_menu_sig || !sync.last_tray_enabled;
        window.sync_tray(
            true,
            &tip,
            &items,
            &|id| engine.menu_items_for(id),
            icon_bytes,
        );
        sync.last_tray_menu_sig = sig;
    } else if sync.last_tray_enabled {
        window.sync_tray(false, "", &[], &|_| Vec::new(), None);
        sync.last_tray_menu_sig.clear();
    }
    sync.last_tray_enabled = tray.enabled;

    for (menu_id, _context) in engine.take_menu_popup_requests() {
        let root = menu_id.filter(|m| !m.is_empty()).unwrap_or_else(|| menu_root.clone());
        show_engine_menu(window, engine, &root);
    }

    for code in window.take_tray_menu_codes() {
        if code > 0 {
            engine.set_menu_code(code);
        }
    }
}

fn show_engine_menu(window: &mut MacWindow, engine: &mut Engine, root_id: &[u8]) {
    let root = if root_id.is_empty() { b"MIN/".to_vec() } else { root_id.to_vec() };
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
    match engine.call_task_at_label("es.IDSubTask", b"es.WindowMinimumTasktray2") {
        Ok(true) => {
            log::info!("dock icon activated: invoked es.WindowMinimumTasktray2");
            engine.set_window_host_state(
                0,
                yu_gfx::WindowHostState {
                    minimized: Some(false),
                    ..Default::default()
                },
            );
        }
        Ok(false) => {
            engine.set_menu_code(1001);
        }
        Err(error) => {
            log::warn!("call es.WindowMinimumTasktray2 failed: {error}; fallback to menu code 1001");
            engine.set_menu_code(1001);
        }
    }
}

fn load_tray_icon_png(engine: &Engine, icon_id: &[u8]) -> Vec<u8> {
    let mut candidates: Vec<String> = Vec::new();
    if icon_id == b"ICONCG" || icon_id.is_empty() {
        candidates.push("cgsys/trayicon".to_string());
    }
    if let Ok(s) = Codec::Cp932.decode(icon_id, b"tray-icon") {
        let trimmed = s.trim_start_matches(':').trim_start_matches("/W0/").trim_start_matches(':').to_string();
        if !trimmed.is_empty() && trimmed.is_ascii() {
            candidates.push(trimmed);
        }
    }
    candidates.push("cgsys/trayicon".to_string());

    if let Ok(source) = engine.project().open_source() {
        for base in candidates {
            for candidate in [base.clone(), format!("{base}.png")] {
                let norm = candidate.replace('/', "\\");
                if let Ok(key) = yu_vfs::LookupKey::new(norm.as_bytes(), Codec::Cp932)
                    && let Ok(bytes) = source.open(&key)
                    && let Ok(tex) = yu_render::core::texture::decode_asset(&bytes, yu_render::core::RenderTuning::default())
                    && let Ok(png) = yu_render::core::png::png_bytes(&yu_render::core::Surface {
                        width: tex.width,
                        height: tex.height,
                        rgba: tex.rgba,
                    })
                {
                    return png;
                }
            }
        }
    }
    Vec::new()
}

fn decode_script_text(bytes: &[u8], tunnel: Option<&yu_format::text::TunnelTable>) -> String {
    if bytes.is_empty() {
        return String::new();
    }
    if let Some(t) = tunnel {
        let (chars, _) = yu_format::text::TextCodec::with_tunnel(Codec::Cp932, t).decode_lossy(bytes);
        return chars.into_iter().collect();
    }
    Codec::Cp932
        .decode(bytes, b"script-text")
        .unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
}

fn handle_engine_dialogs(window: &MacWindow, engine: &mut Engine) {
    if engine.pending_dialogs().is_empty() {
        return;
    }
    let tunnel = engine.text_tunnel();
    while let Some(request) = engine.pending_dialogs().first().cloned() {
        if std::env::var_os("EUPHORIA_TEST_HOLD_DIALOGS").is_some() {
            let text = decode_script_text(&request.text, tunnel.as_ref());
            println!("SELFTEST dialog_held id={} text={text:?}", request.id);
            break;
        }
        if let Ok(button) = std::env::var("EUPHORIA_AUTO_DIALOG_BUTTON")
            && let Ok(btn) = button.parse::<u8>()
        {
            let text_bytes = if request.requires_text() { Some(b"player" as &[u8]) } else { None };
            log::warn!("auto-answering dialog id={} with button={btn}", request.id);
            if let Err(error) = engine.answer_dialog(request.id, btn, text_bytes) {
                log::warn!("answer_dialog failed: {error}");
                break;
            }
            continue;
        }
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
    dec.read_to_end(&mut out).map_err(|e| format!("zlib decompress failed: {e}"))?;
    Ok(out)
}

pub fn embedded_font_bytes() -> Result<Vec<Arc<Vec<u8>>>, String> {
    let mut out = Vec::with_capacity(EMBEDDED_FONTS_Z.len());
    for z in EMBEDDED_FONTS_Z {
        out.push(Arc::new(decompress_z(z)?));
    }
    Ok(out)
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

    if std::env::var_os("EUPHORIA_FONT_FAMILIES").is_some() {
        // SAFETY: single-threaded startup before worker threads read environment variables.
        unsafe { std::env::remove_var("EUPHORIA_FONT_FAMILIES") };
    }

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
    let subtitle_refs: Vec<(&[u8], &[u8])> = subtitle_files.iter().map(|(n, b)| (n.as_slice(), b.as_slice())).collect();
    let subtitle_store = yu_engine::subtitles::SubtitleStore::from_files(subtitle_refs);
    if let Some(store) = &subtitle_store {
        log::info!("[subtitles] loaded {} embedded subtitle tracks", store.track_names().len());
    }

    let translate_bytes = decompress_z(TRANSLATE_JSON_Z)?;
    let sys_root = dirs.data_root.clone();
    let mut tuning = yu_render::core::RenderTuning {
        prefetch: true,
        prefetch_mb: 192,
        asset_cache_mb: 384,
        snapshot_defer: true,
        bilinear_scale: true,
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

fn prewarm_sound(engine: &mut Engine) {
    let mut keys: Vec<Vec<u8>> = (1..=6).map(|index| format!("SE/SYS{index:03}").into_bytes()).collect();
    keys.push(b"bgm/op".to_vec());
    if let Err(error) = engine.prewarm_sound(keys) {
        log::warn!("sound prewarm failed: {error}");
    }
}

fn prewarm_ui_assets(engine: &mut Engine) {
    if let Some(renderer) = engine.wgpu_renderer_mut() {
        let keys: Vec<Vec<u8>> = ["cgsys/wide_left", "cgsys/wide_right", "cgsys/trayicon"]
            .into_iter()
            .map(|name| name.as_bytes().to_vec())
            .collect();
        renderer.queue_warm_uploads(keys);
    }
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

struct HostInputState {
    quit: bool,
    cursor: (i64, i64),
    last_sent_cursor: Option<(i64, i64)>,
    mouse_moved: bool,
    key_states: BTreeMap<String, bool>,
    pulses: VecDeque<String>,
}

impl Default for HostInputState {
    fn default() -> Self {
        Self {
            quit: false,
            cursor: (512, 384),
            last_sent_cursor: None,
            mouse_moved: false,
            key_states: BTreeMap::new(),
            pulses: VecDeque::new(),
        }
    }
}

impl HostInputState {
    fn set_cursor(&mut self, pos: (i64, i64)) {
        if self.cursor != pos {
            self.cursor = pos;
            self.mouse_moved = true;
        }
    }

    fn release_all_held(&mut self, engine: &mut Engine) {
        let names: Vec<String> = self.key_states.keys().cloned().collect();
        for name in names {
            self.key_states.insert(name.clone(), false);
            engine.set_input(&name, false);
        }
        engine.set_input("MOUSE_L", false);
        engine.set_input("MOUSE_R", false);
        engine.set_input("MOUSE_M", false);
        self.last_sent_cursor = None;
    }

    fn reset_held(&mut self, engine: &mut Engine) {
        self.release_all_held(engine);
    }

    fn flush(&mut self, engine: &mut Engine) {
        for pulse in self.pulses.drain(..) {
            engine.pulse_input(&pulse);
        }
        if self.mouse_moved || self.last_sent_cursor != Some(self.cursor) {
            engine.set_cursor(self.cursor.0, self.cursor.1);
            self.last_sent_cursor = Some(self.cursor);
            self.mouse_moved = false;
        }
    }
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
                let prev = state.key_states.get(&name).copied().unwrap_or(false);
                if prev != *down || (*down && !*repeat) {
                    state.key_states.insert(name.clone(), *down);
                    engine.set_input(&name, *down);
                }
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
                engine.set_cursor(pos.0, pos.1);
                state.last_sent_cursor = Some(pos);
                state.mouse_moved = false;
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
                engine.set_cursor(pos.0, pos.1);
                state.last_sent_cursor = Some(pos);
                state.mouse_moved = false;
            }
            let name = mouse_button_name(*button_number);
            let prev = state.key_states.get(name).copied().unwrap_or(false);
            if prev != *down {
                state.key_states.insert(name.to_string(), *down);
                engine.set_input(name, *down);
            }
        }
        RawInputEvent::Scroll { delta_y } => {
            let button = if *delta_y > 0.0 { "MOUSE_U" } else { "MOUSE_D" };
            let count = (*delta_y).abs().round().clamp(1.0, 6.0) as usize;
            for _ in 0..count {
                state.pulses.push_back(button.to_string());
            }
        }
    }
}

fn run_scripted_self_test(
    window: &mut MacWindow,
    ctx: &GpuContext,
    presenter: &mut MetalPresenter,
    engine: &mut Engine,
    plan: &str,
) -> Result<(), String> {
    let mut events: Vec<(u32, String, bool)> = Vec::new();
    let mut actions: Vec<(u32, String, String)> = Vec::new();
    let mut shots: Vec<(u32, String)> = Vec::new();
    let mut max_f = 0u32;
    for step in plan.split(';') {
        if step.trim().is_empty() {
            continue;
        }
        if let Some(rest) = step.strip_prefix("shot@") {
            let (f, path) = rest.split_once(':').ok_or("bad shot spec")?;
            let frame = f.parse::<u32>().map_err(|_| "bad shot frame")?;
            shots.push((frame, path.to_string()));
            max_f = max_f.max(frame);
        } else if let Some(rest) = step.strip_prefix("cursor@") {
            let (f, xy) = rest.split_once(':').ok_or("bad cursor spec")?;
            let (xs, ys) = xy.split_once(',').ok_or("bad cursor xy")?;
            let frame = f.parse::<u32>().map_err(|_| "bad cursor frame")?;
            events.push((frame, format!("__CURSOR__{xs},{ys}"), true));
        } else if let Some(rest) = step.strip_prefix("do@") {
            let (f, spec) = rest.split_once(':').ok_or("bad action spec")?;
            let frame = f.parse::<u32>().map_err(|_| "bad action frame")?;
            let (op, arg) = spec.split_once('=').unwrap_or((spec, ""));
            actions.push((frame, op.to_string(), arg.to_string()));
            max_f = max_f.max(frame + 1);
        } else {
            let (range, key) = step.split_once(':').ok_or("bad key step")?;
            let (s, e) = range.split_once('-').ok_or("bad range")?;
            let start = s.parse::<u32>().map_err(|_| "bad start")?;
            let end = e.parse::<u32>().map_err(|_| "bad end")?;
            events.push((start, key.to_string(), true));
            events.push((end, key.to_string(), false));
            max_f = max_f.max(end);
        }
    }
    let total = max_f + 60;
    let mut sync = WindowSync::default();
    let mut input_state = HostInputState::default();
    let virtual_realtime = !std::env::var_os("EUPHORIA_SELF_TEST_FIXED_TICK").is_some();
    let step_ms: u64 = std::env::var("EUPHORIA_SELF_TEST_STEP_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(33);
    let clock_start = Instant::now();
    let sleep_ms: u64 = std::env::var("EUPHORIA_SELF_TEST_SLEEP_MS")
        .ok()
        .and_then(|s| s.parse().ok())
        .unwrap_or(0);
    for i in 0..=total {
        handle_engine_dialogs(window, engine);
        window.pump_once();
        for (frame, key, down) in &events {
            if i == *frame {
                if let Some(coords) = key.strip_prefix("__CURSOR__") {
                    if let Some((xs, ys)) = coords.split_once(',') {
                        engine.set_cursor(xs.parse().unwrap_or(0), ys.parse().unwrap_or(0));
                    }
                } else {
                    engine.set_input(key, *down);
                }
            }
        }
        for (frame, op, arg) in &actions {
            if i == *frame {
                match op.as_str() {
                    "winmin" => engine.request_window_minimize(),
                    "winclose" => engine.request_window_close(),
                    "menucmd" => {
                        let code: i64 = arg.parse().unwrap_or(0);
                        engine.set_menu_code(code);
                    }
                    "trayclick" => restore_from_tray_direct(engine),
                    "dockreopen" => handle_dock_reopen(window, engine),
                    "inject_dock" => { DOCK_REOPEN_PENDING.with(|c| c.set(true)); handle_dock_reopen(window, engine); },
                    "minimize_os" => window.minimize_to_dock(),
                    "deminiaturize_os" => {
                        window.restore_from_minimize();
                        restore_from_tray_direct(engine);
                    }
                    "menupopup" => {
                        let root = if arg.is_empty() {
                            engine.tray_state().map(|t| t.menu_id).filter(|m| !m.is_empty()).unwrap_or_else(|| b"MIN/".to_vec())
                        } else {
                            arg.as_bytes().to_vec()
                        };
                        let items = engine.menu_items_for(&root);
                        println!("SELFTEST menupopup root={:?} items={}", String::from_utf8_lossy(&root), items.len());
                        for it in &items {
                            println!(
                                "SELFTEST menu_item id={} code={} name={}",
                                String::from_utf8_lossy(&it.id),
                                it.code,
                                decode_script_text(&it.name, engine.text_tunnel().as_ref())
                            );
                        }
                    }
                    "inject_raw" => {
                        let raw: Vec<RawInputEvent> = match arg.as_str() {
                            "quit" => vec![RawInputEvent::Quit],
                            "minbtn" => vec![RawInputEvent::HostMinimizeButton],
                            _ => Vec::new(),
                        };
                        for ev in &raw {
                            apply_raw_event(ev, window, engine, &mut input_state);
                        }
                    }
                    "keycode" => {
                        let (kc_s, mod_flag) = arg.split_once(':').unwrap_or((arg.as_str(), ""));
                        let kc: u16 = kc_s.parse().unwrap_or(0);
                        if mod_flag == "opt_down" || mod_flag == "opt_up" {
                            let opt_down = mod_flag == "opt_down";
                            apply_raw_event(
                                &RawInputEvent::Key { keycode: 0x3a, down: opt_down, repeat: false },
                                window, engine, &mut input_state,
                            );
                            
                        }
                        let only_down = mod_flag == "down";
                        let only_up = mod_flag == "up";
                        if only_down || only_up {
                            apply_raw_event(
                                &RawInputEvent::Key { keycode: kc, down: only_down, repeat: false },
                                window, engine, &mut input_state,
                            );
                            println!("SELFTEST action frame={i} op=keycode arg={arg}");
                            continue;
                        }
                        apply_raw_event(
                            &RawInputEvent::Key { keycode: kc, down: true, repeat: false },
                            window,
                            engine,
                            &mut input_state,
                        );
                        apply_raw_event(
                            &RawInputEvent::Key { keycode: kc, down: false, repeat: false },
                            window,
                            engine,
                            &mut input_state,
                        );
                    }
                    "noop" => {}
                    "answer_dialog" => {
                        if let Some(req) = engine.pending_dialogs().first().cloned() {
                            let btn: u8 = arg.parse().unwrap_or(1);
                            let text = if req.requires_text() { Some(b"player" as &[u8]) } else { None };
                            let _ = engine.answer_dialog(req.id, btn, text);
                        }
                    }
                    _ => {}
                }
                println!("SELFTEST action frame={i} op={op} arg={arg}");
            }
        }
        for event in window.poll_events() {
            match event {
                RawInputEvent::ReopenRequested => {
                    DOCK_REOPEN_PENDING.with(|c| c.set(true));
                    handle_dock_reopen(window, engine);
                }
                other => apply_raw_event(&other, window, engine, &mut input_state),
            }
        }
        if input_state.quit {
            engine.request_window_close();
            input_state.quit = false;
            input_state.release_all_held(engine);
        }
        input_state.flush(engine);
        if virtual_realtime {
            engine
                .tick_realtime_at(clock_start + Duration::from_millis(u64::from(i) * step_ms))
                .map_err(|e| format!("realtime tick {i} failed: {e}"))?;
        } else {
            engine.tick().map_err(|e| format!("scripted tick {i} failed: {e}"))?;
        }
        for code in window.take_tray_menu_codes() {
            if code > 0 {
                engine.set_menu_code(code);
            }
        }
        if engine.tray_state().is_some_and(|t| t.enabled) {
            for (menu_id, _) in engine.take_menu_popup_requests() {
                let root = menu_id.unwrap_or_else(|| engine.tray_state().map(|t| t.menu_id).unwrap_or_default());
                println!("SELFTEST script_menuact root={:?} items={}", String::from_utf8_lossy(&root), engine.menu_items_for(&root).len());
            }
        }
        sync_window_with_engine(window, engine, &mut sync);
        if i % 10 == 0 || shots.iter().any(|(f, _)| *f == i) {
            let tray = engine.tray_state().unwrap_or_default();
            println!(
                "SELFTEST state f={i} title={:?} min={} max={} fs={} tray={} menu_n={} dialogs={} frame_no={} lifecycle={:?} script_errs={} txt={} last_dialog={}",
                window.window_title(),
                window.is_minimized(),
                window.is_maximized(),
                window.fullscreen_flag(),
                tray.enabled,
                engine.menu_items_for(b"MIN/").len(),
                engine.pending_dialogs().len(),
                engine.last_report().frame,
                engine.lifecycle(),
                engine.script_errors().len(),
                decode_script_text(&engine.debug_text_state().map(|(t, _)| t).unwrap_or_default(), engine.text_tunnel().as_ref()).chars().take(16).collect::<String>().replace('"', ""),
                engine.pending_dialogs().first().map(|r| decode_script_text(&r.text, engine.text_tunnel().as_ref())).unwrap_or_default(),
            );
        }
        if i % 5 == 0 || shots.iter().any(|(f, _)| *f == i) {
            let (bw, bh) = window.backing_size();
            presenter.resize(&ctx.device, bw, bh);
            if !window.is_minimized() {
                if let Err(error) = presenter.present(ctx, engine) {
                    log::warn!("self-test present failed at frame {i}: {error}");
                }
            }
        }
        for (f, path) in &shots {
            if *f == i {
                save_screen_target(ctx, engine, Path::new(path))?;
                println!("scripted shot at frame {i}: {path}");
            }
        }
        if sleep_ms > 0 {
            std::thread::sleep(Duration::from_millis(sleep_ms));
        }
    }
    println!("SELFTEST script_errors={:?}", engine.script_errors());
    Ok(())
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
        let is_btn = raw_id
            .windows(4)
            .any(|w| w == b"/BT.")
            && !raw_id.windows(b"/BT.MASK".len()).any(|w| w == b"/BT.MASK");
        if !is_btn {
            continue;
        }
        let size = layer.image_size().or_else(|| match &layer.texture {
            yu_gfx::TextureRef::Asset(key) => gfx.asset_size(key),
            _ => None,
        });
        if yu_host::cursor::rect_contains(size, layer.transform.x, layer.transform.y, layer.affine_scale(), layer.clip, cursor) {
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
    if let Ok(plan) = std::env::var("EUPHORIA_SELF_TEST_PLAN") {
        return run_scripted_self_test(window, ctx, presenter, engine, &plan);
    }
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
            && let (Some(path), Some((_, width, height, texture))) =
                (target_path.as_ref(), engine.wgpu_renderer().and_then(|r| r.screen_target()))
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

fn save_screen_target(ctx: &GpuContext, engine: &Engine, path: &Path) -> Result<(), String> {
    let (_id, width, height, texture) = engine
        .wgpu_renderer()
        .and_then(|r| r.screen_target())
        .ok_or_else(|| "engine has no GPU screen target".to_string())?;
    let rgba = yu_render::wgpu::readback::dump_texture(ctx, texture, width, height)
        .map_err(|e| format!("read GPU screen target: {e}"))?;
    let surface = yu_render::core::Surface { width, height, rgba };
    yu_render::core::png::write_png(path, &surface)
        .map_err(|e| format!("write screenshot {}: {e}", path.display()))?;
    Ok(())
}
