pub mod pointer;

#[derive(Clone, Copy)]
pub struct YuEvent {
    pub kind: u8,
    pub code: u8,
    pub value: u8,
    pub x: f32,
    pub y: f32,
}

impl YuEvent {
    pub fn quit() -> Self {
        Self {
            kind: 0,
            code: 0,
            value: 0,
            x: 0.0,
            y: 0.0,
        }
    }

    pub fn button(code: u8, pressed: bool) -> Self {
        Self {
            kind: 1,
            code,
            value: u8::from(pressed),
            x: 0.0,
            y: 0.0,
        }
    }

    pub fn cursor(x: f32, y: f32) -> Self {
        Self {
            kind: 2,
            code: 0,
            value: 0,
            x,
            y,
        }
    }

    pub fn pad_button(button: u8, pressed: bool) -> Self {
        Self {
            kind: 3,
            code: button,
            value: u8::from(pressed),
            x: 0.0,
            y: 0.0,
        }
    }

    pub fn axis(kind: u8, x: f32) -> Self {
        Self {
            kind,
            code: 0,
            value: 0,
            x,
            y: 0.0,
        }
    }
}

pub fn apply_axis_event(pointer_stick: &mut (f32, f32), scroll_y: &mut f32, event: &YuEvent) {
    match event.kind {
        5 => pointer_stick.0 = event.x,
        6 => pointer_stick.1 = event.x,
        7 => *scroll_y = event.x,
        _ => {}
    }
}

pub(crate) const AXIS_DEADZONE: i16 = 8000;

pub fn axis_value(raw: i16) -> f32 {
    if raw > -AXIS_DEADZONE && raw < AXIS_DEADZONE {
        0.0
    } else if raw < 0 {
        f32::from(raw) / 32768.0
    } else {
        f32::from(raw) / 32767.0
    }
}

pub fn map_coordinate(value: f32, start: i32, size: i32) -> f32 {
    if size <= 0 {
        return 0.0;
    }
    ((value - start as f32) / size as f32).clamp(0.0, 1.0)
}

pub(crate) const WHEEL_DEADZONE: f32 = 0.35;

pub fn wheel_direction(scroll_y: f32) -> i8 {
    if scroll_y < -WHEEL_DEADZONE {
        -1
    } else if scroll_y > WHEEL_DEADZONE {
        1
    } else {
        0
    }
}

pub fn wheel_button(direction: i8) -> Option<&'static str> {
    match direction {
        -1 => Some("MOUSE_U"),
        1 => Some("MOUSE_D"),
        _ => None,
    }
}

pub(crate) const POINTER_MAX_SPEED: f32 = 1200.0;

#[derive(Default)]
pub struct PointerMotion {
    previous: (f32, f32),
    held: f32,
}

impl PointerMotion {
    pub fn step(&mut self, stick: (f32, f32), elapsed: f32) -> (f32, f32) {
        if stick.0 * self.previous.0 + stick.1 * self.previous.1 <= 0.0 {
            self.held = 0.0;
        }
        self.previous = stick;
        let dt = elapsed.min(0.05);
        let t = ((self.held + dt * 0.5 - 0.10) / 0.35).clamp(0.0, 1.0);
        self.held = (self.held + dt).min(0.45);
        let ramp = t * t * (3.0 - 2.0 * t);
        pointer_velocity(stick, dt, ramp)
    }
}

pub fn pointer_velocity(stick: (f32, f32), elapsed: f32, ramp: f32) -> (f32, f32) {
    let length = (stick.0 * stick.0 + stick.1 * stick.1).sqrt();
    if length <= 0.0 {
        return (0.0, 0.0);
    }
    let curve = length.min(1.0);
    let cruise = POINTER_MAX_SPEED * curve * curve * curve;
    let precise = (900.0 * curve * curve * curve).min(96.0);
    let speed = precise + (cruise - precise) * ramp;
    let scale = speed * elapsed / length;
    (stick.0 * scale, stick.1 * scale)
}

pub fn adopt_engine_cursor(
    cursor: &mut (i64, i64),
    sent: &mut Option<(i64, i64)>,
    subpixel: &mut (f32, f32),
    engine_cursor: (i64, i64),
) {
    if *cursor != engine_cursor {
        *cursor = engine_cursor;
        *sent = Some(engine_cursor);
        *subpixel = (0.0, 0.0);
    }
}

pub fn advance_pointer_axis(current: i64, carry: f32, delta: f32, limit: i64) -> (i64, f32) {
    let value = current as f32 + carry + delta;
    let integer = value.trunc() as i64;
    let fraction = value - integer as f32;
    if integer < 0 {
        (0, 0.0)
    } else if integer > limit {
        (limit, 0.0)
    } else {
        (integer, fraction)
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum HostAction {
    SaveMenu,
    LoadMenu,
    Config,
    QuickSave,
    CloseConfig,
}

impl HostAction {
    pub fn label(self) -> &'static [u8] {
        match self {
            Self::SaveMenu => b"ES.GAMEMAIN.BTN.SAVE.ON",
            Self::LoadMenu => b"ES.GAMEMAIN.BTN.LOAD.ON",
            Self::Config => b"ES.GAMEMAIN.BTN.MENU.ON",
            Self::QuickSave => b"ES.GAMEMAIN.BTN.QSAVE.ON.LEnd",
            Self::CloseConfig => b"ES.CONFIG.BTN.BACK.ON",
        }
    }

    pub fn title_label(self) -> &'static [u8] {
        match self {
            Self::Config => b"ES.TITLE.BTN.CONFIG.ON",
            _ => self.label(),
        }
    }
}

pub fn pad_button_code(button: u8) -> u8 {
    match button {
        0 => 1,
        1 => 2,
        2 => 16,
        3 => 17,
        4 => 6,
        6 => 18,
        9 => 15,
        10 => 19,
        11 => 7,
        12 => 8,
        13 => 9,
        14 => 10,
        _ => 0,
    }
}

pub fn host_action(code: u8) -> Option<HostAction> {
    match code {
        16 => Some(HostAction::SaveMenu),
        17 => Some(HostAction::LoadMenu),
        18 => Some(HostAction::Config),
        19 => Some(HostAction::QuickSave),
        _ => None,
    }
}

pub fn button_names(code: u8) -> &'static [&'static str] {
    match code {
        1 | 13 => &["MOUSE_L"],
        2 => &["MOUSE_R"],
        14 => &["MOUSE_R", "KEY_ESC"],
        3 => &["KEY_SPACE"],
        4 => &["KEY_TAB"],
        5 | 6 => &["KEY_ESC"],
        7 => &["KEY_UP"],
        8 => &["KEY_DOWN"],
        9 => &["KEY_LEFT"],
        10 => &["KEY_RIGHT"],
        11 => &["MOUSE_U"],
        12 => &["MOUSE_D"],
        15 => &["KEY_CTRL"],
        _ => &[],
    }
}
