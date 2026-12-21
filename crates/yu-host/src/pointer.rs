#![forbid(unsafe_code)]

use yu_model::input::InputSettings;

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

pub fn cursor_frame(settings: &InputSettings, state: CursorState, input: CursorInput, now_ms: u64) -> CursorFrame {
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
        state: CursorState { shown, awake, wake_ms },
        command,
        time_requested,
    }
}
