use std::time::Duration;
use std::time::Instant;

use yu_engine::engine::Engine;

use crate::app::WINDOW_TITLE;
use crate::input;
use crate::window::TrayEventKind;
use crate::window::WinWindow;

#[derive(Default)]
pub(crate) struct WindowSync {
    pub(crate) force_unpause_until: Option<Instant>,
    pub(crate) last_tray_enabled: bool,
    pub(crate) last_title_set: Option<String>,
    pub(crate) cursor_kind: i64,
    pub(crate) cursor_asset: Vec<u8>,
    pub(crate) cursor_custom: Option<(u32, u32, Vec<u8>, u32, u32)>,
    pub(crate) engine_paused: bool,
    pub(crate) background_exec: bool,
}

pub(crate) fn sync_window_with_engine(
    window: &mut WinWindow,
    engine: &mut Engine,
    sync: &mut WindowSync,
    input_state: Option<&mut input::HostInputState>,
) {
    if let Some((vw, vh)) = engine
        .gfx_state()
        .map(|g| (g.config.viewport.width, g.config.viewport.height))
    {
        window.last_logical_size = (vw, vh);
        window.set_logical_size(vw, vh);
    }
    if let Some((resize_en, fs_btn)) = engine
        .last_frame()
        .and_then(|f| f.windows.iter().find(|w| w.number == 0).cloned())
        .map(|w| (w.resize_enabled, w.fullscreen_button))
        .or_else(|| {
            engine
                .main_window_state()
                .map(|w| (w.resize_enabled, w.fullscreen_button))
        })
    {
        window.set_frame_options(resize_en != 0, fs_btn != 0);
    }
    let req = yu_host::window_sync::take_main_window_requests(engine);
    if let Some(mode) = req.minimize {
        window.apply_minimize_mode(mode);
        if mode != 0
            && let Some(state) = input_state
        {
            state.release_all_held(engine);
        }
    }
    if let Some(max) = req.maximize {
        window.set_maximized(max);
    }
    if let Some((cw, ch)) = yu_host::window_sync::resolve_client_resize(
        req.resize,
        yu_host::window_sync::WindowResizeContext {
            current: window.client_size_logical(),
            logical: window.last_logical_size,
            fullscreen: window.fullscreen_flag(),
            maximized: window.is_maximized(),
        },
    ) {
        window.set_client_size(cw, ch);
    }
    if let Some((x, y)) = req.pos {
        window.set_logical_position(x, y);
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
                minimized: window.is_minimized(),
                maximized: window.is_maximized(),
                active: window.app_active && !window.tray_hidden,
                client_size: window.client_size(),
                pos: window.outer_pos(),
            },
        );
    }

    let desired_title = yu_host::tray::window_title_for(engine, WINDOW_TITLE);
    if sync.last_title_set.as_deref() != Some(desired_title.as_str()) {
        window.set_title(&desired_title);
        sync.last_title_set = Some(desired_title);
    }

    let tray = engine.tray_state().unwrap_or_default();
    if tray.enabled {
        let tip: &[u8] = if tray.name.is_empty() {
            WINDOW_TITLE.as_bytes()
        } else {
            tray.name.as_slice()
        };
        window.tray.sync(true, tip, None);
    } else if sync.last_tray_enabled {
        window.tray.remove_icon();
    }
    sync.last_tray_enabled = tray.enabled;

    for (menu_id, _context) in engine.take_menu_popup_requests() {
        let root = menu_id.unwrap_or_else(|| tray.menu_id.clone());
        show_engine_menu(window, engine, &root);
    }
}

fn show_engine_menu(window: &mut WinWindow, engine: &mut Engine, root_id: &[u8]) {
    let root = yu_host::tray::menu_root(root_id);
    let items = engine.menu_items_for(&root);
    if let Some(res) = window.tray.show_menu(&items, &|id| engine.menu_items_for(id)) {
        if res.restore_direct {
            restore_game_window_now(window, engine);
        } else if let Some(code) = res.command {
            log::info!("menu selected code={code}");
            engine.set_menu_code(code);
        }
    }
}

fn restore_from_tray_direct(engine: &mut Engine) {
    yu_host::tray::restore_from_tray(engine);
}

fn restore_game_window_now_with_sync(window: &mut WinWindow, engine: &mut Engine, sync: &mut WindowSync) {
    sync.force_unpause_until = Some(Instant::now() + Duration::from_millis(2000));
    restore_game_window_now(window, engine);
}

pub(crate) fn restore_game_window_now(window: &mut WinWindow, engine: &mut Engine) {
    let in_tray = window.tray_hidden || window.is_minimized() || engine.tray_state().is_some_and(|t| t.enabled);
    window.restore_from_tray_window();
    window.focus_window();
    window.request_redraw();
    if in_tray {
        restore_from_tray_direct(engine);
        engine.set_window_host_state(
            0,
            yu_gfx::WindowHostState {
                minimized: Some(false),
                active: Some(true),
                ..Default::default()
            },
        );
    }
}

pub(crate) fn handle_tray_events(
    events: Vec<TrayEventKind>,
    window: &mut WinWindow,
    engine: &mut Engine,
    sync: &mut WindowSync,
) {
    for ev in events {
        match ev {
            TrayEventKind::LeftUp | TrayEventKind::LeftDown | TrayEventKind::DoubleClick => {
                if !window.tray.try_mark_activate() {
                    continue;
                }
                let in_tray =
                    window.tray_hidden || window.is_minimized() || engine.tray_state().is_some_and(|t| t.enabled);
                if in_tray {
                    restore_game_window_now(window, engine);
                } else {
                    window.restore_from_tray_window();
                    window.focus_window();
                }
            }
            TrayEventKind::ContextMenu => {
                let root = engine.tray_state().map_or_else(
                    || yu_host::tray::menu_root(&[]),
                    |t| yu_host::tray::menu_root(&t.menu_id),
                );
                if let Some(res) = {
                    let items = engine.menu_items_for(&root);
                    window.tray.show_menu(&items, &|id| engine.menu_items_for(id))
                } {
                    if res.restore_direct {
                        restore_game_window_now_with_sync(window, engine, sync);
                    } else if let Some(code) = res.command {
                        log::info!("tray menu selected code={code}");
                        engine.set_menu_code(code);
                    }
                }
            }
        }
    }
}

pub(crate) fn handle_engine_dialogs(window: &WinWindow, engine: &mut Engine) {
    if engine.pending_dialogs().is_empty() {
        return;
    }
    let tunnel = engine.text_tunnel();
    while let Some(request) = engine.pending_dialogs().first().cloned() {
        let answer = window.present_dialog_with_tunnel(&request, tunnel.as_ref());
        let mut text_bytes = answer
            .text
            .as_deref()
            .and_then(|t| yu_format::codec::encode(t, b"dialog-answer").ok());
        if request.requires_text() && text_bytes.is_none() {
            text_bytes = Some(Vec::new());
        }
        if let Err(e) = engine.answer_dialog(request.id, answer.button, text_bytes.as_deref()) {
            log::warn!("answer_dialog failed: {e}");
            break;
        }
    }
}
