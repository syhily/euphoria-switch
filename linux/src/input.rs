use winit::event::MouseButton;
use winit::keyboard::KeyCode;

pub fn keycode_to_button_name(code: KeyCode) -> Option<&'static str> {
    Some(match code {
        KeyCode::KeyA => "A",
        KeyCode::KeyB => "B",
        KeyCode::KeyC => "C",
        KeyCode::KeyD => "D",
        KeyCode::KeyE => "E",
        KeyCode::KeyF => "F",
        KeyCode::KeyG => "G",
        KeyCode::KeyH => "H",
        KeyCode::KeyI => "I",
        KeyCode::KeyJ => "J",
        KeyCode::KeyK => "K",
        KeyCode::KeyL => "L",
        KeyCode::KeyM => "M",
        KeyCode::KeyN => "N",
        KeyCode::KeyO => "O",
        KeyCode::KeyP => "P",
        KeyCode::KeyQ => "Q",
        KeyCode::KeyR => "R",
        KeyCode::KeyS => "S",
        KeyCode::KeyT => "T",
        KeyCode::KeyU => "U",
        KeyCode::KeyV => "V",
        KeyCode::KeyW => "W",
        KeyCode::KeyX => "X",
        KeyCode::KeyY => "Y",
        KeyCode::KeyZ => "Z",
        KeyCode::Digit0 => "0",
        KeyCode::Digit1 => "1",
        KeyCode::Digit2 => "2",
        KeyCode::Digit3 => "3",
        KeyCode::Digit4 => "4",
        KeyCode::Digit5 => "5",
        KeyCode::Digit6 => "6",
        KeyCode::Digit7 => "7",
        KeyCode::Digit8 => "8",
        KeyCode::Digit9 => "9",
        KeyCode::Numpad0 => "NUM0",
        KeyCode::Numpad1 => "NUM1",
        KeyCode::Numpad2 => "NUM2",
        KeyCode::Numpad3 => "NUM3",
        KeyCode::Numpad4 => "NUM4",
        KeyCode::Numpad5 => "NUM5",
        KeyCode::Numpad6 => "NUM6",
        KeyCode::Numpad7 => "NUM7",
        KeyCode::Numpad8 => "NUM8",
        KeyCode::Numpad9 => "NUM9",
        KeyCode::NumpadDecimal => "NUMDEC",
        KeyCode::NumpadMultiply => "NUMMUL",
        KeyCode::NumpadAdd => "NUMADD",
        KeyCode::NumpadDivide => "NUMDIV",
        KeyCode::NumpadSubtract => "NUMSUB",
        KeyCode::Enter | KeyCode::NumpadEnter => "ENTER",
        KeyCode::Space => "SPACE",
        KeyCode::Escape => "ESC",
        KeyCode::Tab => "TAB",
        KeyCode::Backspace => "BS",
        KeyCode::Delete => "DELETE",
        KeyCode::Insert => "INSERT",
        KeyCode::ArrowUp => "UP",
        KeyCode::ArrowDown => "DOWN",
        KeyCode::ArrowLeft => "LEFT",
        KeyCode::ArrowRight => "RIGHT",
        KeyCode::ControlLeft | KeyCode::ControlRight => "CTRL",
        KeyCode::ShiftLeft | KeyCode::ShiftRight => "SHIFT",
        KeyCode::AltLeft | KeyCode::AltRight => "ALT",
        KeyCode::Home => "HOME",
        KeyCode::End => "END",
        KeyCode::PageUp => "PAGEUP",
        KeyCode::PageDown => "PAGEDOWN",
        KeyCode::F1 => "F1",
        KeyCode::F2 => "F2",
        KeyCode::F3 => "F3",
        KeyCode::F4 => "F4",
        KeyCode::F5 => "F5",
        KeyCode::F6 => "F6",
        KeyCode::F7 => "F7",
        KeyCode::F8 => "F8",
        KeyCode::F9 => "F9",
        KeyCode::F10 => "F10",
        KeyCode::F11 => "F11",
        KeyCode::F12 => "F12",
        KeyCode::F13 => "F13",
        KeyCode::F14 => "F14",
        KeyCode::F15 => "F15",
        KeyCode::F16 => "F16",
        KeyCode::F17 => "F17",
        KeyCode::F18 => "F18",
        KeyCode::F19 => "F19",
        KeyCode::F20 => "F20",
        KeyCode::F21 => "F21",
        KeyCode::F22 => "F22",
        KeyCode::F23 => "F23",
        KeyCode::F24 => "F24",
        KeyCode::Minus => "HYPHEN",
        KeyCode::Comma => "COMMA",
        KeyCode::Period => "PERIOD",
        KeyCode::Slash => "SLASH",
        KeyCode::Backslash | KeyCode::IntlBackslash => "BACKSLASH",
        KeyCode::IntlYen => "YEN",
        KeyCode::Semicolon => "SEMICOLON",
        KeyCode::Equal => "COLON",
        KeyCode::NumLock => "NUMLOCK",
        KeyCode::ScrollLock => "SCROLL",
        KeyCode::Backquote => "CIRCUMFLEX",
        KeyCode::Help => "HELP",
        _ => return None,
    })
}

pub fn button_name_for_keycode(code: KeyCode) -> Option<String> {
    keycode_to_button_name(code).map(|name| format!("KEY_{name}"))
}

pub fn mouse_button_name(button: MouseButton) -> Option<&'static str> {
    match button {
        MouseButton::Left => Some("MOUSE_L"),
        MouseButton::Right => Some("MOUSE_R"),
        MouseButton::Middle => Some("MOUSE_M"),
        _ => None,
    }
}

pub fn wheel_lines(delta: &winit::event::MouseScrollDelta) -> f32 {
    match delta {
        winit::event::MouseScrollDelta::LineDelta(_, y) => *y,
        winit::event::MouseScrollDelta::PixelDelta(pos) => (pos.y / 40.0) as f32,
    }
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
