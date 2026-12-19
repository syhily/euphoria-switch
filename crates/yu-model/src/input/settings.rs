use crate::input::PAD_BASE;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct InputSettings {
    pub keyboard: bool,

    pub mouse: bool,

    pub pad: bool,

    pub mouse_mode: u8,

    pub mouse_time_ms: i64,

    pub move_reactive: bool,

    pub click_reactive: bool,

    pub wheel_reactive: bool,

    pub cursor: i64,

    pub cursor_hotspot: (i64, i64),

    pub cursor_id: Vec<u8>,

    pub cursor_warp: Option<(Option<i64>, Option<i64>)>,
}

impl Default for InputSettings {
    fn default() -> Self {
        Self {
            keyboard: true,
            mouse: true,
            pad: true,

            mouse_mode: 1,
            mouse_time_ms: 2500,
            move_reactive: true,
            click_reactive: true,
            wheel_reactive: true,
            cursor: 0,
            cursor_hotspot: (0, 0),
            cursor_id: Vec::new(),
            cursor_warp: None,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum InputSource {
    Keyboard,
    Mouse,
    Pad,
}

pub fn source_of_code(code: u16) -> InputSource {
    if code == 0 {
        InputSource::Keyboard
    } else if code <= 7 {
        InputSource::Mouse
    } else if code >= PAD_BASE as u16 {
        InputSource::Pad
    } else {
        InputSource::Keyboard
    }
}
