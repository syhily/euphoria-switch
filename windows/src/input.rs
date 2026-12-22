use yu_engine::engine::Engine;

use crate::window::RawInputEvent;
use crate::window::TrayEventKind;
use crate::window::WinWindow;

#[derive(Default)]
pub(crate) struct HostInputState {
    input: yu_host::input::HostInputBuffer,
    pub(crate) tray_events: Vec<TrayEventKind>,
}

impl std::ops::Deref for HostInputState {
    type Target = yu_host::input::HostInputBuffer;
    fn deref(&self) -> &Self::Target {
        &self.input
    }
}

impl std::ops::DerefMut for HostInputState {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.input
    }
}

impl HostInputState {
    pub(crate) fn drain_tray_events(&mut self) -> Vec<TrayEventKind> {
        std::mem::take(&mut self.tray_events)
    }
}

pub(crate) fn apply_raw_event(
    event: &RawInputEvent,
    window: &mut WinWindow,
    engine: &mut Engine,
    state: &mut HostInputState,
) {
    match event {
        RawInputEvent::Quit => {
            state.quit = true;
        }
        RawInputEvent::FocusLost => state.release_all_held(engine),
        RawInputEvent::AppActiveState(active) => {
            window.app_active = *active;
            if !active {
                state.release_all_held(engine);
            }
        }
        RawInputEvent::HostMinimizeButton => {
            engine.request_window_minimize();
        }
        RawInputEvent::HostMaximizeToggle => {
            window.apply_toggle_maximize();
        }
        RawInputEvent::HostRestoreButton => {
            window.set_maximized(false);
        }
        RawInputEvent::WindowMinimizedState(min) => {
            if !*min {
                window.tray_hidden = false;
                engine.set_window_host_state(
                    0,
                    yu_gfx::WindowHostState {
                        minimized: Some(false),
                        ..Default::default()
                    },
                );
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
        RawInputEvent::WindowActiveState(_) => {}
        RawInputEvent::HostMenuCommand(id) => {
            if *id == i64::from(crate::window::IDM_RESET_WINDOW_SIZE) {
                window.reset_to_default_size();
                let (w, h) = window.client_size_logical();
                engine.set_window_host_state(
                    0,
                    yu_gfx::WindowHostState {
                        client_size: Some(yu_gfx::SizeU32 { width: w, height: h }),
                        ..Default::default()
                    },
                );
            } else {
                engine.set_menu_code(*id);
            }
        }
        RawInputEvent::Tray(kind) => {
            state.tray_events.push(*kind);
        }
        RawInputEvent::Key { vk, down, repeat } => {
            if let Some(name) = button_name_for_vk(*vk) {
                state.press_key_filtered(&name, *down, *repeat);
            }
        }
        RawInputEvent::MouseMoved { point } => {
            let (vw, vh) = window.client_size();
            let vp = engine.viewport();
            if let Some(pos) = yu_host::viewport::window_point_to_game(
                point.x,
                point.y,
                f64::from(vw),
                f64::from(vh),
                vp.width,
                vp.height,
            ) {
                state.set_cursor(pos);
            }
        }
        RawInputEvent::MouseButton { button, down, point } => {
            let (vw, vh) = window.client_size();
            let vp = engine.viewport();
            if let Some(pos) = yu_host::viewport::window_point_to_game(
                point.x,
                point.y,
                f64::from(vw),
                f64::from(vh),
                vp.width,
                vp.height,
            ) {
                state.set_cursor(pos);
            }
            state.update_key_state(button, *down);
        }
        RawInputEvent::Wheel { delta } => {
            let count = (delta.unsigned_abs() as i32 / 120).clamp(1, 6) as usize;
            state.queue_scroll(*delta > 0, count);
        }
        RawInputEvent::ClosePopupMenu => {}
    }
}

pub fn button_name_for_vk(vk: u16) -> Option<String> {
    let base: &str = match vk {
        0x41..=0x5a => {
            const LETTERS: [&str; 26] = [
                "A", "B", "C", "D", "E", "F", "G", "H", "I", "J", "K", "L", "M", "N", "O", "P", "Q", "R", "S", "T",
                "U", "V", "W", "X", "Y", "Z",
            ];
            LETTERS[usize::from(vk - 0x41)]
        }
        0x30..=0x39 => {
            const DIGITS: [&str; 10] = ["0", "1", "2", "3", "4", "5", "6", "7", "8", "9"];
            DIGITS[usize::from(vk - 0x30)]
        }
        0x60..=0x69 => {
            const NUMS: [&str; 10] = [
                "NUM0", "NUM1", "NUM2", "NUM3", "NUM4", "NUM5", "NUM6", "NUM7", "NUM8", "NUM9",
            ];
            NUMS[usize::from(vk - 0x60)]
        }
        0x70..=0x87 => {
            const FKEYS: [&str; 24] = [
                "F1", "F2", "F3", "F4", "F5", "F6", "F7", "F8", "F9", "F10", "F11", "F12", "F13", "F14", "F15", "F16",
                "F17", "F18", "F19", "F20", "F21", "F22", "F23", "F24",
            ];
            FKEYS[usize::from(vk - 0x70)]
        }
        0x08 => "BS",
        0x09 => "TAB",
        0x0d => "ENTER",
        0x10 | 0xa0 | 0xa1 => "SHIFT",
        0x11 | 0xa2 | 0xa3 => "CTRL",
        0x12 | 0xa4 | 0xa5 => "ALT",
        0x1b => "ESC",
        0x20 => "SPACE",
        0x21 => "PAGEUP",
        0x22 => "PAGEDOWN",
        0x23 => "END",
        0x24 => "HOME",
        0x25 => "LEFT",
        0x26 => "UP",
        0x27 => "RIGHT",
        0x28 => "DOWN",
        0x2d => "INSERT",
        0x2e => "DELETE",
        0x2f => "HELP",
        0x6a => "NUMMUL",
        0x6b => "NUMADD",
        0x6d => "NUMSUB",
        0x6e => "NUMDEC",
        0x6f => "NUMDIV",
        0x90 => "NUMLOCK",
        0x91 => "SCROLL",
        0xba => "SEMICOLON",
        0xbb => "COLON",
        0xbc => "COMMA",
        0xbd => "HYPHEN",
        0xbe => "PERIOD",
        0xbf => "SLASH",
        0xc0 => "AT",
        0xdb => "LEFTBRACKET",
        0xdc => "YEN",
        0xdd => "RIGHTBRACKET",
        0xde => "CIRCUMFLEX",
        0xe2 => "BACKSLASH",
        _ => return None,
    };
    Some(format!("KEY_{base}"))
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::button_name_for_vk;

    #[test]
    fn vk_mapping_matches_original_windows_keys() {
        assert_eq!(button_name_for_vk(0x0d).as_deref(), Some("KEY_ENTER"));
        assert_eq!(button_name_for_vk(0x1b).as_deref(), Some("KEY_ESC"));
        assert_eq!(button_name_for_vk(0x08).as_deref(), Some("KEY_BS"));
        assert_eq!(button_name_for_vk(0x2e).as_deref(), Some("KEY_DELETE"));
        assert_eq!(button_name_for_vk(u16::from(b'H')).as_deref(), Some("KEY_H"));
        assert_eq!(button_name_for_vk(0x7b).as_deref(), Some("KEY_F12"));
        assert_eq!(button_name_for_vk(0x69).as_deref(), Some("KEY_NUM9"));
        assert_eq!(button_name_for_vk(0x2d).as_deref(), Some("KEY_INSERT"));
        for vk in [
            0x08u16, 0x09, 0x0d, 0x10, 0x11, 0x12, 0x1b, 0x20, 0x21, 0x22, 0x23, 0x24, 0x25, 0x26, 0x27, 0x28, 0x2d,
            0x2e, 0x6a, 0x6b, 0x6d, 0x6e, 0x6f, 0x90, 0x91,
        ] {
            let name = button_name_for_vk(vk).unwrap();
            let base = name.strip_prefix("KEY_").unwrap();
            assert!(
                yu_model::input::button_code(base).is_some(),
                "VK {vk:#x} mapped to {name} which is not in engine button ABI"
            );
        }
        for letter in b'A'..=b'Z' {
            let name = button_name_for_vk(u16::from(letter)).unwrap();
            assert!(yu_model::input::button_code(name.strip_prefix("KEY_").unwrap()).is_some());
        }
        for n in 0..10u16 {
            let main_k = button_name_for_vk(0x30 + n).unwrap();
            let pad_k = button_name_for_vk(0x60 + n).unwrap();
            assert!(yu_model::input::button_code(main_k.trim_start_matches("KEY_")).is_some());
            assert!(yu_model::input::button_code(pad_k.trim_start_matches("KEY_")).is_some());
        }
    }

    #[test]
    fn window_point_maps_into_aspect_fitted_game_viewport() {
        let (cx, cy) = yu_host::viewport::window_point_to_game(640.0, 360.0, 1280.0, 720.0, 1024, 768).unwrap();
        assert!((cx - 512).abs() <= 1);
        assert!((cy - 384).abs() <= 1);
        assert!(yu_host::viewport::window_point_to_game(10.0, 10.0, 1280.0, 720.0, 1024, 768).is_none());
    }
}
