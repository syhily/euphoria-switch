use std::fs;
use std::path::PathBuf;
use std::sync::Arc;
use std::time::Duration;
use std::time::Instant;

use winit::application::ApplicationHandler;
use winit::dpi::LogicalPosition;
use winit::dpi::LogicalSize;
use winit::event::ElementState;
use winit::event::WindowEvent;
use winit::event_loop::ActiveEventLoop;
use winit::event_loop::EventLoop;
use winit::keyboard::KeyCode;
use winit::keyboard::PhysicalKey;
use winit::platform::pump_events::EventLoopExtPumpEvents;
use winit::window::Window;
use winit::window::WindowId;
use yu_engine::engine::Engine;
use yu_gfx::WindowHostState;
use yu_host::create::EmbeddedEngineSpec;
use yu_host::cursor::PointerVisibility;
use yu_host::input::HostInputBuffer;
use yu_render::wgpu::DeviceOptions;
use yu_render::wgpu::GpuContext;

use crate::audio::LinuxAudio;
use crate::dialog_ui::SimpleDialogSpec;
use crate::dialog_ui::answer_engine_dialogs;
use crate::dialog_ui::pick_game_folder_dialog;
use crate::dialog_ui::run_simple_dialog;
use crate::input;
use crate::locale::system_ui_language;
use crate::menu_ui::run_menu_popup;
use crate::paths::GAME_TITLE;
use crate::paths::HostDirs;
use crate::paths::LaunchOptions;
use crate::paths::application_support_dir;
use crate::paths::is_game_data_dir;
use crate::paths::remember_game_data_dir;
use crate::paths::resolve_picked_game_dir;
use crate::present::LinuxPresenter;
use crate::present::create_window_on_loop;
use crate::tray::TrayController;
use crate::tray::TrayEvent;
use crate::tray::build_menu_entries;
use crate::ui_draw::FontBook;
use crate::window::LinuxWindow;
use crate::window::WINDOW_TITLE;

include!(concat!(env!("OUT_DIR"), "/embedded_assets.rs"));

#[derive(Debug, Clone, Default)]
pub struct RunOptions {
    pub launch: LaunchOptions,
}

fn pack_z(bytes: &[u8]) -> Result<Vec<u8>, String> {
    yu_host::create::decompress_z(bytes)
}

fn embedded_font_bytes() -> Result<Vec<Arc<Vec<u8>>>, String> {
    [MISANS_Z].into_iter().map(|z| pack_z(z).map(Arc::new)).collect()
}

pub fn build_game_engine(dirs: &HostDirs, ctx: &GpuContext) -> Result<Engine, String> {
    let assets = ASSETS
        .iter()
        .map(|(rel, z)| Ok(((*rel).to_string(), pack_z(z)?)))
        .collect::<Result<Vec<_>, String>>()?;
    let yusub = if YUSUB_Z.is_empty() {
        None
    } else {
        Some(pack_z(YUSUB_Z)?)
    };
    let glyph_sheet = if GLYPH_SHEET_Z.is_empty() {
        None
    } else {
        Some(yu_font::SheetBytes::new(pack_z(GLYPH_SHEET_Z)?))
    };
    let subtitles = SUBTITLES
        .iter()
        .map(|(rel, z)| Ok((rel.as_bytes().to_vec(), pack_z(z)?)))
        .collect::<Result<Vec<_>, String>>()?;
    let fonts = embedded_font_bytes()?;
    EmbeddedEngineSpec {
        data_root: dirs.data_root.clone(),
        save_root: dirs.save_dir.clone(),
        assets,
        fonts,
        subtitles,
        yusub,
        glyph_sheet,
        font_fallback: true,
        text_gpu: false,
        asset_cache_mb: 384,
        gpu_context: Some(ctx.clone()),
    }
    .build()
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

#[derive(Default)]
struct WindowSync {
    last_foreground: Option<bool>,
    background_exec: bool,
    engine_paused: bool,
    cursor_kind: i64,
    cursor_asset: Vec<u8>,
    cursor_custom: Option<(u32, u32, Vec<u8>, u32, u32)>,
    tray_icon_key: Vec<u8>,
    tray_icon_rgba: Option<(u32, u32, Vec<u8>)>,
    last_present_size: Option<(u32, u32)>,
    alt_down: bool,
}

struct ShellParts {
    presenter: LinuxPresenter,
    tray: TrayController,
    fonts: FontBook,
    sync: WindowSync,
}

struct GameHandler<'a> {
    window_id: WindowId,
    window: &'a mut LinuxWindow,
    engine: &'a mut Engine,
    input_state: &'a mut HostInputBuffer,
    alt_down: &'a mut bool,
}

impl GameHandler<'_> {
    fn update_game_cursor(&mut self, lx: f64, ly: f64) {
        let (vw, vh) = self.window.logical_size();
        let vp = self.engine.viewport();
        if let Some(pos) = input::window_point_to_game(lx, ly, vw, vh, vp.width, vp.height) {
            self.input_state.set_cursor(pos);
        }
    }
}

impl ApplicationHandler for GameHandler<'_> {
    fn resumed(&mut self, _event_loop: &ActiveEventLoop) {
        self.window.state.suspended = false;
    }

    fn suspended(&mut self, _event_loop: &ActiveEventLoop) {
        self.window.state.suspended = true;
        self.input_state.release_all_held(self.engine);
    }

    fn window_event(&mut self, _event_loop: &ActiveEventLoop, id: WindowId, event: WindowEvent) {
        if id != self.window_id {
            return;
        }
        match event {
            WindowEvent::CloseRequested => {
                self.input_state.quit = true;
            }
            WindowEvent::Resized(size) => {
                self.window.state.physical_size = (size.width, size.height);
            }
            WindowEvent::ScaleFactorChanged { .. } => {
                self.window.state.physical_size = self.window.backing_size();
            }
            WindowEvent::Focused(focused) => {
                self.window.state.focused = focused;
                if !focused {
                    *self.alt_down = false;
                    self.input_state.release_all_held(self.engine);
                }
                self.engine.set_window_host_state(
                    0,
                    WindowHostState {
                        active: Some(focused),
                        ..Default::default()
                    },
                );
            }
            WindowEvent::Occluded(occluded) => {
                self.window.state.occluded = occluded;
            }
            WindowEvent::ModifiersChanged(modifiers) => {
                *self.alt_down = modifiers.state().alt_key();
            }
            WindowEvent::KeyboardInput { event, .. } => {
                let PhysicalKey::Code(code) = event.physical_key else {
                    return;
                };
                let pressed = event.state == ElementState::Pressed;
                if code == KeyCode::Enter && pressed && *self.alt_down {
                    self.window.toggle_fullscreen();
                    return;
                }
                if let Some(name) = input::button_name_for_keycode(code) {
                    self.input_state.press_key_filtered(&name, pressed, event.repeat);
                }
            }
            WindowEvent::CursorEntered { .. } => {
                self.window.state.cursor_in_client = true;
            }
            WindowEvent::CursorLeft { .. } => {
                self.window.state.cursor_in_client = false;
            }
            WindowEvent::CursorMoved { position, .. } => {
                let scale = self.window.scale_factor().max(0.01);
                let lx = position.x / scale;
                let ly = position.y / scale;
                self.window.set_cursor_logical(lx, ly);
                self.update_game_cursor(lx, ly);
            }
            WindowEvent::MouseInput { state, button, .. } => {
                let (lx, ly) = self.window.cursor_logical();
                self.update_game_cursor(lx, ly);
                if let Some(name) = input::mouse_button_name(button) {
                    self.input_state.update_key_state(name, state.is_pressed());
                }
            }
            WindowEvent::MouseWheel { delta, .. } => {
                let lines = input::wheel_lines(&delta);
                if lines.abs() >= 0.01 {
                    let count = (lines.abs().round() as usize).clamp(1, 6);
                    self.input_state.queue_scroll(lines > 0.0, count);
                }
            }
            _ => {}
        }
    }
}

fn sync_window_with_engine(
    event_loop: &mut EventLoop<()>,
    ctx: &GpuContext,
    window: &mut LinuxWindow,
    engine: &mut Engine,
    parts: &mut ShellParts,
    input_state: &mut HostInputBuffer,
) {
    let req = yu_host::window_sync::take_main_window_requests(engine);
    if let Some(mode) = req.minimize {
        window.apply_minimize_mode(mode);
        if mode != 0 {
            input_state.release_all_held(engine);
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
        if (ws.fullscreen != 0) != window.fullscreen_flag() {
            window.set_fullscreen(ws.fullscreen != 0);
        }
        yu_host::window_sync::report_host_window_state(
            engine,
            yu_host::window_sync::HostStateSnapshot {
                minimized: window.state.minimized,
                maximized: window.is_maximized(),
                active: window.is_foreground(),
                client_size: window.client_size(),
                pos: window.outer_pos(),
            },
        );
    }

    let desired_title = yu_host::tray::window_title_for(engine, WINDOW_TITLE);
    window.set_title(&desired_title);

    let tray = engine.tray_state().unwrap_or_default();
    let menu_root = yu_host::tray::menu_root(&tray.menu_id);
    if tray.enabled {
        let entries = {
            let items = engine.menu_items_for(&menu_root);
            let mut children_of = |id: &[u8]| engine.menu_items_for(id);
            build_menu_entries(&items, 0, &mut children_of)
        };
        if parts.sync.tray_icon_rgba.is_none() || tray.icon_id != parts.sync.tray_icon_key {
            let icon_rgba = yu_host::tray::tray_icon_surface(engine, &tray.icon_id)
                .map(|s| (s.width, s.height, s.rgba))
                .filter(|(w, _, rgba)| *w > 0 && !rgba.is_empty());
            parts.sync.tray_icon_key.clone_from(&tray.icon_id);
            parts.sync.tray_icon_rgba = icon_rgba;
        }
        parts.tray.sync(
            true,
            &desired_title,
            &decode_tray_tooltip(engine, &tray.name),
            entries,
            parts.sync.tray_icon_rgba.clone(),
        );
    } else {
        parts.tray.sync(false, &desired_title, "", Vec::new(), None);
    }

    for (menu_id, _context) in engine.take_menu_popup_requests() {
        let root = menu_id
            .filter(|m| !m.is_empty())
            .map_or_else(|| menu_root.clone(), |m| yu_host::tray::menu_root(&m));
        let items = engine.menu_items_for(&root);
        if items.is_empty() {
            continue;
        }
        let pos = window.cursor_screen_position();
        let chosen = {
            let mut children_of = |id: &[u8]| engine.menu_items_for(id);
            run_menu_popup(event_loop, ctx, items, pos, &mut children_of, &mut parts.fonts)
        };
        if let Some(code) = chosen.filter(|c| *c > 0) {
            engine.set_menu_code(code);
        }
    }
}

fn decode_tray_tooltip(engine: &Engine, name: &[u8]) -> String {
    yu_host::dialog::decode_dialog_text(engine.text_tunnel().as_ref(), name, b"script-text")
}

pub fn run(options: RunOptions) -> Result<(), String> {
    let prompts = system_ui_language().startup_prompts();
    let mut event_loop = EventLoop::new().map_err(|error| format!("winit event loop init failed: {error}"))?;
    let attrs = Window::default_attributes()
        .with_title(WINDOW_TITLE)
        .with_inner_size(LogicalSize::new(f64::from(1024), f64::from(768)))
        .with_min_inner_size(LogicalSize::new(320.0, 240.0));
    let window = create_window_on_loop(&mut event_loop, attrs)?;
    let window_id = window.id();
    let mut shell_window = LinuxWindow::from_arc(Arc::clone(&window), WINDOW_TITLE);
    let mut dirs = HostDirs::resolve(&options.launch).inspect_err(|error| report_startup_error(error))?;
    write_boot_marker(&dirs, "01 window created");

    let mut ctx = GpuContext::new(&DeviceOptions {
        backends: Some(wgpu::Backends::VULKAN),
        error_file: Some(dirs.support_dir.join("error.txt")),
        ..DeviceOptions::default()
    })
    .map_err(|error| {
        let msg = format!("Vulkan adapter/device init failed: {error}");
        report_startup_error(&msg);
        msg
    })?;
    log::info!("Vulkan adapter: {}", ctx.adapter_info.name);
    if std::env::var_os("YU_SPV_DIR").is_none() && !SPV_FILES.is_empty() {
        let decoded = SPV_FILES
            .iter()
            .map(|(rel, z)| Ok(((*rel).to_string(), pack_z(z)?)))
            .collect::<Result<Vec<_>, String>>();
        match decoded {
            Ok(files) => match crate::paths::write_spv_cache(&dirs.support_dir, &files) {
                Ok(dir) => {
                    log::info!("using packaged SPIR-V shaders from {}", dir.display());
                    ctx.spv_dir = Some(dir);
                }
                Err(error) => log::warn!("failed to extract precompiled SPIR-V shaders: {error}"),
            },
            Err(error) => log::warn!("failed to decompress precompiled SPIR-V shaders: {error}"),
        }
    }
    write_boot_marker(&dirs, "02 Vulkan device created");

    let presenter = LinuxPresenter::new(&ctx, &window, shell_window.backing_size())?;
    write_boot_marker(&dirs, "03 surface configured");

    let font_bytes = embedded_font_bytes()?;
    let oppo = font_bytes
        .get(1)
        .or_else(|| font_bytes.first())
        .ok_or_else(|| "embedded OPPOSans font missing".to_string())?;
    let misans = font_bytes
        .first()
        .ok_or_else(|| "embedded MiSans font missing".to_string())?;
    let fonts = FontBook::new((**oppo).clone(), (**misans).clone())?;

    let mut fonts = fonts;
    if !is_game_data_dir(&dirs.data_root) {
        let mut chosen: Option<PathBuf> = None;
        loop {
            let confirm = run_simple_dialog(
                &mut event_loop,
                &ctx,
                Some(&window),
                SimpleDialogSpec {
                    title: prompts.title,
                    body: prompts.message,
                    labels: vec![prompts.confirm.to_string(), prompts.cancel.to_string()],
                    default_index: 0,
                    cancel_index: 1,
                    input_default: None,
                },
                &mut fonts,
            );
            if confirm.button != 1 {
                break;
            }
            let Some(picked) = pick_game_folder_dialog(&dirs.data_root, prompts.picker_title) else {
                break;
            };
            if let Some(resolved) = resolve_picked_game_dir(&picked) {
                chosen = Some(resolved);
                break;
            }
            let invalid_msg = format!(
                "{}{}{}",
                prompts.invalid_message_prefix,
                picked.display(),
                prompts.invalid_message_suffix
            );
            let _ = run_simple_dialog(
                &mut event_loop,
                &ctx,
                Some(&window),
                SimpleDialogSpec {
                    title: prompts.invalid_title,
                    body: &invalid_msg,
                    labels: vec!["OK".to_string()],
                    default_index: 0,
                    cancel_index: 0,
                    input_default: None,
                },
                &mut fonts,
            );
        }
        let Some(data_root) = chosen else {
            let error = format!("{}{}", prompts.cancelled_error, dirs.support_dir.join("game").display());
            report_startup_error(&error);
            return Err(error);
        };
        if let Err(error) = remember_game_data_dir(&dirs.support_dir, &data_root) {
            log::warn!("failed to save selected game directory: {error}");
        }
        dirs = dirs.with_data_root(data_root);
    }

    fs::create_dir_all(&dirs.support_dir).map_err(|e| format!("create {} failed: {e}", dirs.support_dir.display()))?;
    fs::create_dir_all(&dirs.save_dir).map_err(|e| format!("create {} failed: {e}", dirs.save_dir.display()))?;
    let _ = fs::remove_file(dirs.support_dir.join("error.txt"));
    write_boot_marker(&dirs, "04 directories ready");

    let mut engine = match build_game_engine(&dirs, &ctx) {
        Ok(engine) => engine,
        Err(error) => {
            report_startup_error(&error);
            let _ = run_simple_dialog(
                &mut event_loop,
                &ctx,
                Some(&window),
                SimpleDialogSpec {
                    title: GAME_TITLE,
                    body: &error,
                    labels: vec!["OK".to_string()],
                    default_index: 0,
                    cancel_index: 0,
                    input_default: None,
                },
                &mut fonts,
            );
            return Err(error);
        }
    };

    match LinuxAudio::new() {
        Ok(audio) => engine.attach_audio(Box::new(audio)),
        Err(error) => log::warn!("audio init failed, continuing without audio output: {error}"),
    }

    let mut parts = ShellParts {
        presenter,
        tray: TrayController::new(),
        fonts,
        sync: WindowSync::default(),
    };

    write_boot_marker(&dirs, "05 engine and audio ready");

    let frame_interval = Duration::from_micros(16_666);
    let mut next_frame = Instant::now();
    let mut input_state = HostInputBuffer::new((512, 384));
    let mut visibility = PointerVisibility::new((512, 384));
    let started = Instant::now();

    while !input_state.quit {
        answer_engine_dialogs(&mut event_loop, &ctx, &window, &mut engine, &mut parts.fonts);

        {
            let mut handler = GameHandler {
                window_id,
                window: &mut shell_window,
                engine: &mut engine,
                input_state: &mut input_state,
                alt_down: &mut parts.sync.alt_down,
            };
            let _ = event_loop.pump_app_events(Some(Duration::ZERO), &mut handler);
        }

        if input_state.quit {
            if engine.lifecycle().is_terminal() {
                break;
            }
            engine.request_window_close();
            input_state.quit = false;
            input_state.release_all_held(&mut engine);
        }

        for ev in parts.tray.poll_events() {
            match ev {
                TrayEvent::Activate => {
                    if engine.tray_state().is_some_and(|t| t.enabled) {
                        yu_host::tray::restore_from_tray(&mut engine);
                    }
                    shell_window.restore_from_minimize();
                }
                TrayEvent::Command(code) => {
                    if code > 0 {
                        engine.set_menu_code(code);
                    }
                }
            }
        }

        input_state.flush(&mut engine);

        let want_bg = engine.background_exec_enabled();
        let foreground = shell_window.is_foreground();
        if parts.sync.background_exec != want_bg || parts.sync.last_foreground != Some(foreground) {
            parts.sync.background_exec = want_bg;
            parts.sync.last_foreground = Some(foreground);
            engine.set_window_host_state(
                0,
                WindowHostState {
                    active: Some(foreground),
                    ..Default::default()
                },
            );
        }
        let pause_engine = shell_window.state.engine_paused(want_bg);
        if parts.sync.engine_paused && !pause_engine {
            engine.reset_realtime_clock();
            next_frame = Instant::now();
        }
        parts.sync.engine_paused = pause_engine;

        if pause_engine {
            std::thread::sleep(Duration::from_millis(20));
            sync_window_with_engine(
                &mut event_loop,
                &ctx,
                &mut shell_window,
                &mut engine,
                &mut parts,
                &mut input_state,
            );
            continue;
        }

        engine.tick_realtime().map_err(|error| {
            format!(
                "engine tick failed: {error}\n\nscript errors: {:?}",
                engine.script_errors()
            )
        })?;

        let (wx, wy) = engine.take_mouse_warp();
        if wx.is_some() || wy.is_some() {
            let ec = engine.cursor();
            let gx = wx.unwrap_or(ec.0);
            let gy = wy.unwrap_or(ec.1);
            input_state.cursor = (gx, gy);
            input_state.last_sent_cursor = Some((gx, gy));
            engine.set_cursor(gx, gy);
            if shell_window.cursor_in_client() {
                let (vw, vh) = shell_window.logical_size();
                let vp = engine.viewport();
                let (wxp, wyp) = input::game_point_to_window(gx, gy, vw, vh, vp.width, vp.height);
                let _ = window.set_cursor_position(LogicalPosition::new(wxp, wyp));
            }
        }

        let lifecycle = engine.lifecycle();
        if lifecycle.restart() {
            log::info!("engine requested restart");
            engine
                .restart()
                .map_err(|error| format!("engine restart failed: {error}"))?;
            parts.presenter.reset_bindings();
            input_state.reset_held(&mut engine);
            next_frame = Instant::now();
            continue;
        } else if lifecycle.is_terminal() {
            log::info!("engine reached terminal lifecycle: {lifecycle:?}");
            break;
        }

        sync_window_with_engine(
            &mut event_loop,
            &ctx,
            &mut shell_window,
            &mut engine,
            &mut parts,
            &mut input_state,
        );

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
        if kind != parts.sync.cursor_kind || asset != parts.sync.cursor_asset {
            parts.sync.cursor_kind = kind;
            parts.sync.cursor_asset = asset;
            parts.sync.cursor_custom = engine.custom_cursor_snapshot();
        }
        let left_down = input_state.key_states.get("MOUSE_L").copied().unwrap_or(false);
        let click_state = left_down
            || kind == 11
            || yu_host::cursor::pointer_hand(engine.input_settings(), engine.last_frame(), cursor);
        shell_window.update_cursor(
            &mut event_loop,
            visible,
            kind,
            parts.sync.cursor_custom.as_ref(),
            click_state,
        );

        shell_window.state.physical_size = shell_window.backing_size();
        if shell_window.state.can_present() {
            let (bw, bh) = shell_window.backing_size();
            if parts.sync.last_present_size != Some((bw, bh)) {
                parts.presenter.resize(&ctx.device, bw, bh);
                parts.sync.last_present_size = Some((bw, bh));
            }
            if let Err(error) = parts.presenter.present(&ctx, &engine) {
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

    shell_window.force_cursor_visible();
    write_boot_marker(&dirs, "99 clean exit");
    Ok(())
}
