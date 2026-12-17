#![forbid(unsafe_code)]

use yu_rt::input::InputSettings;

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

    yu_rt::input::button_code(&suffix)?;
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn key_codes_match_abi() {
        assert_eq!(key_button("KeyA").as_deref(), Some("KEY_A"));
        assert_eq!(key_button("KeyZ").as_deref(), Some("KEY_Z"));
        assert_eq!(key_button("Digit1").as_deref(), Some("KEY_1"));
        assert_eq!(key_button("Numpad1").as_deref(), Some("KEY_NUM1"));
        assert_eq!(key_button("NumpadAdd").as_deref(), Some("KEY_NUMADD"));
        assert_eq!(key_button("F1").as_deref(), Some("KEY_F1"));
        assert_eq!(key_button("F24").as_deref(), Some("KEY_F24"));
        assert_eq!(key_button("Enter").as_deref(), Some("KEY_ENTER"));
        assert_eq!(key_button("Escape").as_deref(), Some("KEY_ESC"));
        assert_eq!(key_button("ArrowUp").as_deref(), Some("KEY_UP"));
        assert_eq!(key_button("ControlLeft").as_deref(), Some("KEY_CTRL"));
        assert_eq!(key_button("F25"), None);
        assert_eq!(key_button("KeyAA"), None);
        assert_eq!(key_button("BrowserBack"), None);
    }

    #[test]
    fn pointer_and_wheel_map_to_engine_buttons() {
        assert_eq!(
            PointerButton::from_index(0).unwrap().name(),
            Some("MOUSE_L")
        );
        assert_eq!(
            PointerButton::from_index(1).unwrap().name(),
            Some("MOUSE_M")
        );
        assert_eq!(
            PointerButton::from_index(2).unwrap().name(),
            Some("MOUSE_R")
        );
        assert_eq!(PointerButton::from_index(3).unwrap().name(), None);
        assert_eq!(wheel_button(120.0), Some("MOUSE_U"));
        assert_eq!(wheel_button(-120.0), Some("MOUSE_D"));
        assert_eq!(wheel_button(0.0), None);
    }

    #[test]
    fn cursor_mode_policy_matches_manual() {
        let mut s = InputSettings {
            mouse_mode: 0,
            ..Default::default()
        };
        assert!(
            !cursor_visible(&s, CursorClock::default()),
            "MODE 0 stays hidden"
        );
        s.mouse_mode = 2;
        assert!(
            cursor_visible(&s, CursorClock::default()),
            "MODE 2 stays visible"
        );
        s.mouse_mode = 1;
        s.mouse_time_ms = 2500;
        let clock = CursorClock {
            now_ms: 10_000,
            last_keyboard_ms: 9_000,
            last_move_ms: 5_000,
            ..Default::default()
        };
        assert!(
            cursor_visible(&s, clock),
            "still visible 1s after key input, below TIME"
        );
        let clock = CursorClock {
            now_ms: 12_000,
            last_keyboard_ms: 9_000,
            last_move_ms: 5_000,
            ..Default::default()
        };
        assert!(
            !cursor_visible(&s, clock),
            "hidden after TIME without input"
        );
        let clock = CursorClock {
            now_ms: 12_000,
            last_keyboard_ms: 9_000,
            last_move_ms: 11_000,
            ..Default::default()
        };
        assert!(
            cursor_visible(&s, clock),
            "mouse input makes it visible again"
        );
    }

    #[test]
    fn reactive_flags_gate_mouse_wake_in_mode_one() {
        let s = InputSettings {
            mouse_mode: 1,
            mouse_time_ms: 2500,
            click_reactive: false,
            wheel_reactive: false,
            ..Default::default()
        };
        let clock = CursorClock {
            now_ms: 12_000,
            last_keyboard_ms: 9_000,
            last_click_ms: 11_000,
            last_wheel_ms: 11_500,
            ..Default::default()
        };
        assert!(
            !cursor_visible(&s, clock),
            "non-reactive click/wheel do not wake the cursor"
        );
        let clock = CursorClock {
            now_ms: 12_000,
            last_keyboard_ms: 9_000,
            last_wheel_ms: 11_500,
            ..Default::default()
        };
        assert!(!cursor_visible(&s, clock), "wheel_reactive=false");
        let mut wheel = s.clone();
        wheel.wheel_reactive = true;
        assert!(cursor_visible(
            &wheel,
            CursorClock {
                now_ms: 12_000,
                last_keyboard_ms: 9_000,
                last_wheel_ms: 11_500,
                ..Default::default()
            }
        ));
        let mut click = s.clone();
        click.click_reactive = true;
        assert!(cursor_visible(
            &click,
            CursorClock {
                now_ms: 12_000,
                last_keyboard_ms: 9_000,
                last_click_ms: 11_000,
                ..Default::default()
            }
        ));
        let mut move_reactive = wheel;
        move_reactive.move_reactive = false;
        assert!(
            cursor_visible(
                &move_reactive,
                CursorClock {
                    now_ms: 12_000,
                    last_keyboard_ms: 9_000,
                    last_move_ms: 11_000,
                    ..Default::default()
                }
            ),
            "mouse motion wakes the cursor regardless of the MOVE flag"
        );
    }

    fn load_cursor_id(calls: &str) -> i64 {
        let needle = "\"LoadCursorA\",0,";
        let start = calls.find(needle).expect("LoadCursorA call") + needle.len();
        let rest = &calls[start..];
        let end = rest
            .find(|c: char| !c.is_ascii_digit())
            .unwrap_or(rest.len());
        rest[..end].parse().expect("cursor id")
    }

    /// `reverse/evidence/p2_mouse_vectors.flat.tsv` `keyword_groups.cursor_*` (real MOUSE handler
    /// `0x443374`): the `CURSOR` index loads one Win32 standard cursor id (`LoadCursorA(0, id)`,
    /// `SetClassLongA(hwnd, -12, handle)`, `SetCursor(handle)`); 0, 14 and -1 fall back to
    /// `IDC_ARROW` (0x7f00).
    #[test]
    fn cursor_shapes_match_mouse_cursor_vectors() {
        use crate::test_evidence::{get, rows};
        let ev = rows(include_str!(
            "../../../../reverse/evidence/p2_mouse_vectors.flat.tsv"
        ));
        let cases = [
            (0i64, 0x7f00i64, CursorShape::Default),
            (1, 0x7f01, CursorShape::Text),
            (2, 0x7f02, CursorShape::Wait),
            (3, 0x7f03, CursorShape::Crosshair),
            (4, 0x7f04, CursorShape::UpArrow),
            (5, 0x7f82, CursorShape::DiagonalDown),
            (6, 0x7f83, CursorShape::DiagonalUp),
            (7, 0x7f84, CursorShape::HorizontalArrows),
            (8, 0x7f85, CursorShape::VerticalArrows),
            (9, 0x7f86, CursorShape::FourWay),
            (10, 0x7f88, CursorShape::NotAllowed),
            (11, 0x7f89, CursorShape::Hand),
            (12, 0x7f8a, CursorShape::Progress),
            (13, 0x7f8b, CursorShape::Help),
            (14, 0x7f00, CursorShape::Default),
            (-1, 0x7f00, CursorShape::Default),
        ];
        for (index, id, shape) in cases {
            let base = format!("keyword_groups.cursor_{index}");
            let calls = get(&ev, &format!("{base}.calls"));
            assert_eq!(load_cursor_id(calls), id, "{base} LoadCursorA id");
            assert!(calls.contains("\"SetClassLongA\",251666432,4294967284,"));
            assert!(calls.contains("\"SetCursor\","));
            assert_eq!(cursor_shape(index), shape, "{base}");
        }
    }

    /// `p2_mouse_vectors.flat.tsv` `frame_loop.*` (real frame loop `0x4122b2..0x4123d5`): with the
    /// auto-hide flag (`MODE=1`), TIME, the window flags (awake, wake time, moved, MOVE/CLICK/
    /// WHEEL), the key flag, the counters (0 any key, 1/2/4 buttons, 5/6 wheel, 7 move) and the
    /// clock, the cursor shown flag, command byte (1 show / 2 hide), awake flag, wake timestamp
    /// and timeGetTime requests are the recorded ones.
    #[test]
    fn frame_loop_cursor_vectors_drive_cursor_frame() {
        use crate::test_evidence::{get, int, rows};
        let ev = rows(include_str!(
            "../../../../reverse/evidence/p2_mouse_vectors.flat.tsv"
        ));
        let mut names: Vec<String> = Vec::new();
        for (path, _) in &ev {
            if let Some(rest) = path.strip_prefix("frame_loop.") {
                if let Some((name, _)) = rest.split_once('.') {
                    if names.last().map(String::as_str) != Some(name) {
                        names.push(name.to_string());
                    }
                }
            }
        }
        assert_eq!(names.len(), 36);
        for name in &names {
            let prefix = format!("frame_loop.{name}");
            let row = |key: &str| get(&ev, &format!("{prefix}.{key}"));
            let flag = |key: &str| match row(key) {
                "true" => true,
                "false" => false,
                value => int(value) != 0,
            };
            let state = CursorState {
                shown: flag("state.shown"),
                awake: int(row("state.awake")) != 0,
                wake_ms: int(row("state.wake")) as u64,
            };
            let counter = |code: usize| -> i64 {
                ev.iter()
                    .find(|(p, _)| p == &format!("{prefix}.state.counters.{code}"))
                    .map(|(_, v)| int(v))
                    .unwrap_or(0)
            };
            let settings = InputSettings {
                mouse_mode: if int(row("state.autohide")) != 0 {
                    1
                } else {
                    0
                },
                mouse_time_ms: int(row("state.time")),
                move_reactive: int(row("state.move")) != 0,
                click_reactive: int(row("state.click")) != 0,
                wheel_reactive: int(row("state.wheel")) != 0,
                ..Default::default()
            };
            let input = CursorInput {
                keyboard: counter(0) > 0,
                key_flag: int(row("state.key_flag")) != 0,
                mouse_moved: int(row("state.moved")) != 0,
                move_counter: counter(7),
                click_counters: [counter(1), counter(2), counter(4)],
                wheel_counters: [counter(5), counter(6)],
            };
            let now = int(row("state.now")) as u64;
            let out = cursor_frame(&settings, state, input, now);
            assert_eq!(
                out.state.shown,
                int(row("cursor_shown_59675c")) != 0,
                "{name} shown"
            );
            assert_eq!(
                i64::from(out.command),
                int(row("cursor_cmd_7e05dc")),
                "{name} command"
            );
            assert_eq!(
                out.state.awake,
                int(row("win_awake_2b9")) != 0,
                "{name} awake"
            );
            let time_calls = int(row("time_calls"));
            assert_eq!(out.time_requested, time_calls > 0, "{name} time");
            if time_calls == 0 {
                assert_eq!(
                    out.state.wake_ms as i64,
                    int(row("win_wake_2bc")),
                    "{name} wake"
                );
            }
        }
    }
}
