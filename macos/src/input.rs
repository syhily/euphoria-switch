pub mod vk;

use yu_engine::engine::Engine;
use yu_gfx::SizeU32;
use yu_gfx::WindowHostState;

use crate::window::MacWindow;
use crate::window::RawInputEvent;

pub fn keycode_to_button_name(keycode: u16) -> Option<&'static str> {
    Some(match keycode {
        vk::ANSI_A => "A",
        vk::ANSI_B => "B",
        vk::ANSI_C => "C",
        vk::ANSI_D => "D",
        vk::ANSI_E => "E",
        vk::ANSI_F => "F",
        vk::ANSI_G => "G",
        vk::ANSI_H => "H",
        vk::ANSI_I => "I",
        vk::ANSI_J => "J",
        vk::ANSI_K => "K",
        vk::ANSI_L => "L",
        vk::ANSI_M => "M",
        vk::ANSI_N => "N",
        vk::ANSI_O => "O",
        vk::ANSI_P => "P",
        vk::ANSI_Q => "Q",
        vk::ANSI_R => "R",
        vk::ANSI_S => "S",
        vk::ANSI_T => "T",
        vk::ANSI_U => "U",
        vk::ANSI_V => "V",
        vk::ANSI_W => "W",
        vk::ANSI_X => "X",
        vk::ANSI_Y => "Y",
        vk::ANSI_Z => "Z",
        vk::ANSI_0 => "0",
        vk::ANSI_1 => "1",
        vk::ANSI_2 => "2",
        vk::ANSI_3 => "3",
        vk::ANSI_4 => "4",
        vk::ANSI_5 => "5",
        vk::ANSI_6 => "6",
        vk::ANSI_7 => "7",
        vk::ANSI_8 => "8",
        vk::ANSI_9 => "9",
        vk::KEYPAD_0 => "NUM0",
        vk::KEYPAD_1 => "NUM1",
        vk::KEYPAD_2 => "NUM2",
        vk::KEYPAD_3 => "NUM3",
        vk::KEYPAD_4 => "NUM4",
        vk::KEYPAD_5 => "NUM5",
        vk::KEYPAD_6 => "NUM6",
        vk::KEYPAD_7 => "NUM7",
        vk::KEYPAD_8 => "NUM8",
        vk::KEYPAD_9 => "NUM9",
        vk::KEYPAD_DECIMAL => "NUMDEC",
        vk::KEYPAD_MULTIPLY => "NUMMUL",
        vk::KEYPAD_PLUS => "NUMADD",
        vk::KEYPAD_DIVIDE => "NUMDIV",
        vk::KEYPAD_MINUS => "NUMSUB",
        vk::RETURN | vk::KEYPAD_ENTER => "ENTER",
        vk::SPACE => "SPACE",
        vk::ESCAPE => "ESC",
        vk::TAB => "TAB",
        vk::DELETE => "BS",
        vk::FORWARD_DELETE => "DELETE",
        vk::UP_ARROW => "UP",
        vk::DOWN_ARROW => "DOWN",
        vk::LEFT_ARROW => "LEFT",
        vk::RIGHT_ARROW => "RIGHT",
        vk::CONTROL | vk::RIGHT_CONTROL => "CTRL",
        vk::SHIFT | vk::RIGHT_SHIFT => "SHIFT",
        vk::OPTION | vk::RIGHT_OPTION => "ALT",
        vk::HOME => "HOME",
        vk::END => "END",
        vk::PAGE_UP => "PAGEUP",
        vk::PAGE_DOWN => "PAGEDOWN",
        vk::F1 => "F1",
        vk::F2 => "F2",
        vk::F3 => "F3",
        vk::F4 => "F4",
        vk::F5 => "F5",
        vk::F6 => "F6",
        vk::F7 => "F7",
        vk::F8 => "F8",
        vk::F9 => "F9",
        vk::F10 => "F10",
        vk::F11 => "F11",
        vk::F12 => "F12",
        vk::F13 => "F13",
        vk::F14 => "F14",
        vk::F15 => "F15",
        vk::F16 => "F16",
        vk::F17 => "F17",
        vk::F18 => "F18",
        vk::ANSI_MINUS => "HYPHEN",
        vk::ANSI_COMMA => "COMMA",
        vk::ANSI_PERIOD => "PERIOD",
        vk::ANSI_SLASH => "SLASH",
        vk::ANSI_BACKSLASH => "BACKSLASH",
        vk::ANSI_SEMICOLON => "SEMICOLON",
        vk::ANSI_LEFT_BRACKET => "LEFTBRACKET",
        vk::ANSI_RIGHT_BRACKET => "RIGHTBRACKET",
        vk::KEYPAD_CLEAR => "NUMLOCK",
        vk::ANSI_GRAVE => "CIRCUMFLEX",
        vk::HELP => "HELP",
        _ => return None,
    })
}

pub fn button_name_for_keycode(keycode: u16) -> Option<String> {
    keycode_to_button_name(keycode).map(|name| format!("KEY_{name}"))
}

pub fn is_modifier_keycode(keycode: u16) -> bool {
    matches!(
        keycode,
        vk::CONTROL | vk::RIGHT_CONTROL | vk::SHIFT | vk::RIGHT_SHIFT | vk::OPTION | vk::RIGHT_OPTION
    )
}

pub fn window_point_to_game(
    x_points: f64,
    y_from_top_points: f64,
    view_w_points: f64,
    view_h_points: f64,
    game_w: u32,
    game_h: u32,
) -> Option<(i64, i64)> {
    yu_host::viewport::window_point_to_game(
        x_points,
        y_from_top_points,
        view_w_points,
        view_h_points,
        game_w,
        game_h,
    )
}

pub fn game_point_to_window(gx: i64, gy: i64, view_w: f64, view_h: f64, game_w: u32, game_h: u32) -> (f64, f64) {
    yu_host::viewport::game_point_to_window(gx, gy, view_w, view_h, game_w, game_h)
}

thread_local! {
    static DOCK_REOPEN_PENDING: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
}

pub(crate) fn handle_dock_reopen(window: &MacWindow, engine: &mut Engine) {
    let requested = DOCK_REOPEN_PENDING.with(|cell| cell.replace(false));
    if !requested {
        return;
    }
    let tray_enabled = engine.tray_state().is_some_and(|t| t.enabled);
    if tray_enabled {
        yu_host::tray::restore_from_tray(engine);
        window.restore_from_minimize();
    } else if window.is_minimized() {
        window.restore_from_minimize();
    } else {
        window.focus_window();
    }
}

pub(crate) fn apply_raw_event(
    event: &RawInputEvent,
    window: &mut MacWindow,
    engine: &mut Engine,
    state: &mut yu_host::input::HostInputBuffer,
) {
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
                WindowHostState {
                    client_size: Some(SizeU32 { width: w, height: h }),
                    ..Default::default()
                },
            );
        }
        RawInputEvent::MinimizedChanged(min) => {
            if !*min {
                engine.set_window_host_state(
                    0,
                    WindowHostState {
                        minimized: Some(false),
                        ..Default::default()
                    },
                );
                if engine.tray_state().is_some_and(|t| t.enabled) {
                    yu_host::tray::restore_from_tray(engine);
                }
            } else {
                engine.set_window_host_state(
                    0,
                    WindowHostState {
                        minimized: Some(true),
                        ..Default::default()
                    },
                );
            }
        }
        RawInputEvent::FullscreenChanged(fullscreen) => {
            engine.set_window_host_state(
                0,
                WindowHostState {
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
            if *keycode == vk::COMMAND {
                if *down {
                    state.release_all_held(engine);
                }
                return;
            }
            if let Some(name) = button_name_for_keycode(*keycode) {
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
            if let Some(pos) = window_point_to_game(point.x, point.y_from_top, vw, vh, viewport.width, viewport.height)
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
            if let Some(pos) = window_point_to_game(point.x, point.y_from_top, vw, vh, viewport.width, viewport.height)
            {
                state.set_cursor(pos);
            }
            let name = crate::window::mouse_button_name(*button_number);
            state.update_key_state(name, *down);
        }
        RawInputEvent::Scroll { delta_y } => {
            let count = (*delta_y).abs().round().clamp(1.0, 6.0) as usize;
            state.queue_scroll(*delta_y > 0.0, count);
        }
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::button_name_for_keycode;
    use super::game_point_to_window;
    use super::vk;
    use super::window_point_to_game;

    #[test]
    fn keycodes_match_original_windows_vk_names() {
        assert_eq!(button_name_for_keycode(vk::ANSI_A).as_deref(), Some("KEY_A"));
        assert_eq!(button_name_for_keycode(vk::ANSI_S).as_deref(), Some("KEY_S"));
        assert_eq!(button_name_for_keycode(vk::ANSI_L).as_deref(), Some("KEY_L"));
        assert_eq!(button_name_for_keycode(vk::ANSI_H).as_deref(), Some("KEY_H"));
        assert_eq!(button_name_for_keycode(vk::RETURN).as_deref(), Some("KEY_ENTER"));
        assert_eq!(button_name_for_keycode(vk::SPACE).as_deref(), Some("KEY_SPACE"));
        assert_eq!(button_name_for_keycode(vk::DELETE).as_deref(), Some("KEY_BS"));
        assert_eq!(
            button_name_for_keycode(vk::FORWARD_DELETE).as_deref(),
            Some("KEY_DELETE")
        );
        assert_eq!(button_name_for_keycode(vk::ESCAPE).as_deref(), Some("KEY_ESC"));
        assert_eq!(button_name_for_keycode(vk::CONTROL).as_deref(), Some("KEY_CTRL"));
        assert_eq!(button_name_for_keycode(vk::SHIFT).as_deref(), Some("KEY_SHIFT"));
        assert_eq!(button_name_for_keycode(vk::OPTION).as_deref(), Some("KEY_ALT"));
        assert_eq!(button_name_for_keycode(vk::HOME).as_deref(), Some("KEY_HOME"));
        assert_eq!(button_name_for_keycode(vk::F12).as_deref(), Some("KEY_F12"));
        assert_eq!(button_name_for_keycode(vk::F11).as_deref(), Some("KEY_F11"));
        assert_eq!(button_name_for_keycode(vk::UP_ARROW).as_deref(), Some("KEY_UP"));
        assert_eq!(button_name_for_keycode(vk::DOWN_ARROW).as_deref(), Some("KEY_DOWN"));
        assert_eq!(button_name_for_keycode(vk::KEYPAD_9).as_deref(), Some("KEY_NUM9"));
        assert_eq!(button_name_for_keycode(vk::KEYPAD_6).as_deref(), Some("KEY_NUM6"));

        for key in [
            "ENTER", "SPACE", "BS", "DELETE", "ESC", "CTRL", "SHIFT", "ALT", "HOME", "F12", "F11", "UP", "DOWN",
            "NUM9", "NUM6", "A", "S", "L", "H", "N", "M", "P", "C", "V", "W", "T", "Q", "E",
        ] {
            assert!(yu_model::input::button_code(key).is_some(), "missing VK code for {key}");
        }
        assert_eq!(
            button_name_for_keycode(vk::KEYPAD_CLEAR).as_deref(),
            Some("KEY_NUMLOCK")
        );
        assert_eq!(
            button_name_for_keycode(vk::ANSI_GRAVE).as_deref(),
            Some("KEY_CIRCUMFLEX")
        );
        assert_eq!(button_name_for_keycode(0xffff), None);
        for keycode in [
            vk::ANSI_A,
            vk::ANSI_SEMICOLON,
            vk::ANSI_MINUS,
            vk::ANSI_COMMA,
            vk::ANSI_PERIOD,
            vk::ANSI_SLASH,
            vk::ANSI_BACKSLASH,
            vk::ANSI_LEFT_BRACKET,
            vk::ANSI_RIGHT_BRACKET,
            vk::ANSI_GRAVE,
            vk::KEYPAD_CLEAR,
            vk::HELP,
        ] {
            let name = button_name_for_keycode(keycode).unwrap();
            assert!(
                yu_model::input::button_code(name.trim_start_matches("KEY_")).is_some(),
                "keycode {keycode:#x} mapped to {name} missing from engine button ABI"
            );
        }
    }

    #[test]
    fn window_point_maps_into_aspect_fitted_game_viewport() {
        let view_w = 1280.0;
        let view_h = 720.0;
        let (cx, cy) = window_point_to_game(640.0, 360.0, view_w, view_h, 1024, 768).unwrap();
        assert!((cx - 511).abs() <= 1);
        assert!((cy - 383).abs() <= 1);
        assert!(window_point_to_game(-10.0, 10.0, view_w, view_h, 1024, 768).is_none());
        for gx in (0..1024).step_by(17) {
            for gy in (0..768).step_by(19) {
                let (wx, wy) = game_point_to_window(gx, gy, view_w, view_h, 1024, 768);
                assert_eq!(window_point_to_game(wx, wy, view_w, view_h, 1024, 768), Some((gx, gy)));
            }
        }
    }
}
