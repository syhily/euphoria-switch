#![forbid(unsafe_code)]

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

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum CursorShape {
    Default,
    Text,
    Wait,
    Crosshair,
    UpArrow,
    DiagonalDown,
    DiagonalUp,
    HorizontalArrows,
    VerticalArrows,
    FourWay,
    NotAllowed,
    Hand,
    Progress,
    Help,
}

pub fn cursor_shape(index: i64) -> CursorShape {
    match index {
        1 => CursorShape::Text,
        2 => CursorShape::Wait,
        3 => CursorShape::Crosshair,
        4 => CursorShape::UpArrow,
        5 => CursorShape::DiagonalDown,
        6 => CursorShape::DiagonalUp,
        7 => CursorShape::HorizontalArrows,
        8 => CursorShape::VerticalArrows,
        9 => CursorShape::FourWay,
        10 => CursorShape::NotAllowed,
        11 => CursorShape::Hand,
        12 => CursorShape::Progress,
        13 => CursorShape::Help,
        _ => CursorShape::Default,
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorClock {
    pub now_ms: u64,
    pub last_keyboard_ms: u64,
    pub last_move_ms: u64,
    pub last_click_ms: u64,
    pub last_wheel_ms: u64,
}

pub fn cursor_visible(settings: &InputSettings, clock: CursorClock) -> bool {
    match settings.mouse_mode {
        0 => false,
        2 => true,
        _ => {
            let last_mouse = clock
                .last_move_ms
                .max(if settings.click_reactive {
                    clock.last_click_ms
                } else {
                    0
                })
                .max(if settings.wheel_reactive {
                    clock.last_wheel_ms
                } else {
                    0
                });
            if clock.last_keyboard_ms > last_mouse {
                clock.now_ms.saturating_sub(clock.last_keyboard_ms)
                    < settings.mouse_time_ms.max(0) as u64
            } else {
                true
            }
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorState {
    pub shown: bool,
    pub awake: bool,
    pub wake_ms: u64,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CursorInput {
    pub keyboard: bool,
    pub key_flag: bool,
    pub mouse_moved: bool,
    pub move_counter: i64,
    pub click_counters: [i64; 3],
    pub wheel_counters: [i64; 2],
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CursorFrame {
    pub state: CursorState,
    pub command: u8,
    pub time_requested: bool,
}

pub fn cursor_frame(
    settings: &InputSettings,
    state: CursorState,
    input: CursorInput,
    now_ms: u64,
) -> CursorFrame {
    let autohide = settings.mouse_mode == 1;
    let time_ms = settings.mouse_time_ms.max(0) as u64;
    let mut shown = state.shown;
    let mut awake = state.awake;
    let mut wake_ms = state.wake_ms;
    let mut command = 0;
    let mut time_requested = false;
    if autohide && !awake && input.keyboard {
        awake = true;
        wake_ms = now_ms;
        time_requested = true;
    }
    if awake {
        if wake_ms.saturating_add(time_ms) < now_ms && shown {
            shown = false;
            command = 2;
        }
        if autohide
            && (input.mouse_moved
                || input.key_flag
                || (settings.move_reactive && input.move_counter > 0)
                || (settings.click_reactive && input.click_counters.iter().any(|c| *c > 0))
                || (settings.wheel_reactive && input.wheel_counters.iter().any(|c| *c > 0)))
        {
            awake = false;
            if !shown {
                shown = true;
                command = 1;
            }
        }
    }
    CursorFrame {
        state: CursorState {
            shown,
            awake,
            wake_ms,
        },
        command,
        time_requested,
    }
}
