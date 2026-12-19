#![forbid(unsafe_code)]

mod cursor;
pub use cursor::CursorClock;
pub use cursor::CursorFrame;
pub use cursor::CursorInput;
pub use cursor::CursorShape;
pub use cursor::CursorState;
pub use cursor::cursor_frame;
pub use cursor::cursor_shape;
pub use cursor::cursor_visible;
use yu_model::input::InputSettings;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum PointerButton {
    Left,
    Middle,
    Right,

    Other(u16),
}

impl PointerButton {
    pub fn from_index(index: i64) -> Option<Self> {
        match index {
            0 => Some(Self::Left),
            1 => Some(Self::Middle),
            2 => Some(Self::Right),
            3 => Some(Self::Other(3)),
            4 => Some(Self::Other(4)),
            _ => None,
        }
    }

    pub fn name(self) -> Option<&'static str> {
        match self {
            Self::Left => Some("MOUSE_L"),
            Self::Middle => Some("MOUSE_M"),
            Self::Right => Some("MOUSE_R"),
            Self::Other(_) => None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum MouseActivity {
    Move,
    Click,
    Wheel,
}

pub fn mouse_activity_reactive(settings: &InputSettings, activity: MouseActivity) -> bool {
    match activity {
        MouseActivity::Move => settings.move_reactive,
        MouseActivity::Click => settings.click_reactive,
        MouseActivity::Wheel => settings.wheel_reactive,
    }
}

pub fn wheel_button(delta_y: f64) -> Option<&'static str> {
    if delta_y > 0.0 {
        Some("MOUSE_U")
    } else if delta_y < 0.0 {
        Some("MOUSE_D")
    } else {
        None
    }
}

pub fn key_button(physical_code: &str) -> Option<String> {
    let suffix = if let Some(rest) = physical_code.strip_prefix("Key") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_uppercase() {
            rest.to_string()
        } else {
            return None;
        }
    } else if let Some(rest) = physical_code.strip_prefix("Digit") {
        if rest.len() == 1 && rest.as_bytes()[0].is_ascii_digit() {
            rest.to_string()
        } else {
            return None;
        }
    } else if let Some(rest) = physical_code.strip_prefix("Numpad") {
        format!("NUM{}", rest.to_ascii_uppercase())
    } else if is_function_key(physical_code) {
        physical_code.to_string()
    } else {
        let named = match physical_code {
            "Enter" => "ENTER",
            "Space" => "SPACE",
            "Escape" => "ESC",
            "Tab" => "TAB",
            "Backspace" => "BS",
            "ShiftLeft" | "ShiftRight" => "SHIFT",
            "ControlLeft" | "ControlRight" => "CTRL",
            "AltLeft" | "AltRight" => "ALT",
            "ArrowUp" => "UP",
            "ArrowDown" => "DOWN",
            "ArrowLeft" => "LEFT",
            "ArrowRight" => "RIGHT",
            "PageUp" => "PAGEUP",
            "PageDown" => "PAGEDOWN",
            "Home" => "HOME",
            "End" => "END",
            "Insert" => "INSERT",
            "Delete" => "DELETE",
            "NumLock" => "NUMLOCK",
            "ScrollLock" => "SCROLL",
            "Help" => "HELP",
            _ => return None,
        };
        named.to_string()
    };

    yu_model::input::button_code(&suffix)?;
    Some(format!("KEY_{suffix}"))
}

fn is_function_key(code: &str) -> bool {
    let Some(rest) = code.strip_prefix('F') else {
        return false;
    };
    let Ok(n) = rest.parse::<u8>() else {
        return false;
    };
    (1..=24).contains(&n)
}
