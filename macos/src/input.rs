use yu_engine::engine::Engine;
use yu_gfx::SizeU32;
use yu_gfx::WindowHostState;

use crate::window::MacWindow;
use crate::window::RawInputEvent;

pub mod vk {
    pub const ANSI_A: u16 = 0x00;
    pub const ANSI_S: u16 = 0x01;
    pub const ANSI_D: u16 = 0x02;
    pub const ANSI_F: u16 = 0x03;
    pub const ANSI_H: u16 = 0x04;
    pub const ANSI_G: u16 = 0x05;
    pub const ANSI_Z: u16 = 0x06;
    pub const ANSI_X: u16 = 0x07;
    pub const ANSI_C: u16 = 0x08;
    pub const ANSI_V: u16 = 0x09;
    pub const ANSI_B: u16 = 0x0b;
    pub const ANSI_Q: u16 = 0x0c;
    pub const ANSI_W: u16 = 0x0d;
    pub const ANSI_E: u16 = 0x0e;
    pub const ANSI_R: u16 = 0x0f;
    pub const ANSI_Y: u16 = 0x10;
    pub const ANSI_T: u16 = 0x11;
    pub const ANSI_1: u16 = 0x12;
    pub const ANSI_2: u16 = 0x13;
    pub const ANSI_3: u16 = 0x14;
    pub const ANSI_4: u16 = 0x15;
    pub const ANSI_6: u16 = 0x16;
    pub const ANSI_5: u16 = 0x17;
    pub const ANSI_EQUAL: u16 = 0x18;
    pub const ANSI_9: u16 = 0x19;
    pub const ANSI_7: u16 = 0x1a;
    pub const ANSI_MINUS: u16 = 0x1b;
    pub const ANSI_8: u16 = 0x1c;
    pub const ANSI_0: u16 = 0x1d;
    pub const ANSI_RIGHT_BRACKET: u16 = 0x1e;
    pub const ANSI_O: u16 = 0x1f;
    pub const ANSI_U: u16 = 0x20;
    pub const ANSI_LEFT_BRACKET: u16 = 0x21;
    pub const ANSI_I: u16 = 0x22;
    pub const ANSI_P: u16 = 0x23;
    pub const RETURN: u16 = 0x24;
    pub const ANSI_L: u16 = 0x25;
    pub const ANSI_J: u16 = 0x26;
    pub const ANSI_QUOTE: u16 = 0x27;
    pub const ANSI_K: u16 = 0x28;
    pub const ANSI_SEMICOLON: u16 = 0x29;
    pub const ANSI_BACKSLASH: u16 = 0x2a;
    pub const ANSI_COMMA: u16 = 0x2b;
    pub const ANSI_SLASH: u16 = 0x2c;
    pub const ANSI_N: u16 = 0x2d;
    pub const ANSI_M: u16 = 0x2e;
    pub const ANSI_PERIOD: u16 = 0x2f;
    pub const TAB: u16 = 0x30;
    pub const SPACE: u16 = 0x31;
    pub const ANSI_GRAVE: u16 = 0x32;
    pub const DELETE: u16 = 0x33;
    pub const KEYPAD_DECIMAL: u16 = 0x41;
    pub const KEYPAD_MULTIPLY: u16 = 0x43;
    pub const KEYPAD_PLUS: u16 = 0x45;
    pub const KEYPAD_CLEAR: u16 = 0x47;
    pub const KEYPAD_DIVIDE: u16 = 0x4b;
    pub const KEYPAD_ENTER: u16 = 0x4c;
    pub const KEYPAD_MINUS: u16 = 0x4e;
    pub const KEYPAD_0: u16 = 0x52;
    pub const KEYPAD_1: u16 = 0x53;
    pub const KEYPAD_2: u16 = 0x54;
    pub const KEYPAD_3: u16 = 0x55;
    pub const KEYPAD_4: u16 = 0x56;
    pub const KEYPAD_5: u16 = 0x57;
    pub const KEYPAD_6: u16 = 0x58;
    pub const KEYPAD_7: u16 = 0x59;
    pub const KEYPAD_8: u16 = 0x5b;
    pub const KEYPAD_9: u16 = 0x5c;
    pub const ESCAPE: u16 = 0x35;
    pub const COMMAND: u16 = 0x37;
    pub const SHIFT: u16 = 0x38;
    pub const CAPS_LOCK: u16 = 0x39;
    pub const OPTION: u16 = 0x3a;
    pub const CONTROL: u16 = 0x3b;
    pub const RIGHT_SHIFT: u16 = 0x3c;
    pub const RIGHT_OPTION: u16 = 0x3d;
    pub const RIGHT_CONTROL: u16 = 0x3e;
    pub const F17: u16 = 0x40;
    pub const F20: u16 = 0x5a;
    pub const F18: u16 = 0x4a;
    pub const F19: u16 = 0x4b;
    pub const F5: u16 = 0x60;
    pub const F6: u16 = 0x61;
    pub const F7: u16 = 0x62;
    pub const F3: u16 = 0x63;
    pub const F8: u16 = 0x64;
    pub const F9: u16 = 0x65;
    pub const F11: u16 = 0x67;
    pub const F13: u16 = 0x69;
    pub const F16: u16 = 0x6a;
    pub const F14: u16 = 0x6b;
    pub const F10: u16 = 0x6d;
    pub const F12: u16 = 0x6f;
    pub const F15: u16 = 0x70;
    pub const HELP: u16 = 0x72;
    pub const HOME: u16 = 0x73;
    pub const PAGE_UP: u16 = 0x74;
    pub const FORWARD_DELETE: u16 = 0x75;
    pub const F4: u16 = 0x76;
    pub const END: u16 = 0x77;
    pub const F2: u16 = 0x78;
    pub const PAGE_DOWN: u16 = 0x79;
    pub const F1: u16 = 0x7a;
    pub const LEFT_ARROW: u16 = 0x7b;
    pub const RIGHT_ARROW: u16 = 0x7c;
    pub const DOWN_ARROW: u16 = 0x7d;
    pub const UP_ARROW: u16 = 0x7e;
}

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
mod tests {
    use super::*;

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
