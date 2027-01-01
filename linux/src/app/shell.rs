use winit::event_loop::EventLoop;
use yu_engine::engine::Engine;
use yu_host::input::HostInputBuffer;
use yu_render::wgpu::GpuContext;

use crate::menu_ui::run_menu_popup;
use crate::present::LinuxPresenter;
use crate::tray::TrayController;
use crate::tray::build_menu_entries;
use crate::ui_draw::FontBook;
use crate::window::LinuxWindow;
use crate::window::WINDOW_TITLE;

#[derive(Default)]
pub(super) struct WindowSync {
    pub(super) last_foreground: Option<bool>,
    pub(super) background_exec: bool,
    pub(super) engine_paused: bool,
    pub(super) cursor_kind: i64,
    pub(super) cursor_asset: Vec<u8>,
    pub(super) cursor_custom: Option<(u32, u32, Vec<u8>, u32, u32)>,
    pub(super) tray_icon_key: Vec<u8>,
    pub(super) tray_icon_rgba: Option<(u32, u32, Vec<u8>)>,
    pub(super) last_present_size: Option<(u32, u32)>,
    pub(super) alt_down: bool,
}

pub(super) struct ShellParts {
    pub(super) presenter: LinuxPresenter,
    pub(super) tray: TrayController,
    pub(super) fonts: FontBook,
    pub(super) sync: WindowSync,
}

pub(super) fn sync_window_with_engine(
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

pub(super) fn decode_tray_tooltip(engine: &Engine, name: &[u8]) -> String {
    yu_host::dialog::decode_dialog_text(engine.text_tunnel().as_ref(), name, b"script-text")
}
