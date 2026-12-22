pub fn apply_axis_event(pointer_stick: &mut (f32, f32), scroll_y: &mut f32, kind: u8, value: f32) {
    match kind {
        5 => pointer_stick.0 = value,
        6 => pointer_stick.1 = value,
        7 => *scroll_y = value,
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

#[derive(Default)]
pub struct HostInputBuffer {
    pub quit: bool,
    pub cursor: (i64, i64),
    pub last_sent_cursor: Option<(i64, i64)>,
    pub mouse_moved: bool,
    pub key_states: std::collections::BTreeMap<String, bool>,
    pub pulses: std::collections::VecDeque<String>,
    dirty_keys: Vec<String>,
}

impl HostInputBuffer {
    pub fn new(initial_cursor: (i64, i64)) -> Self {
        Self {
            cursor: initial_cursor,
            ..Self::default()
        }
    }

    pub fn set_cursor(&mut self, pos: (i64, i64)) {
        if self.cursor != pos {
            self.cursor = pos;
            self.mouse_moved = true;
        }
    }

    pub fn key_down(&self, name: &str) -> bool {
        self.key_states.get(name).copied().unwrap_or(false)
    }

    pub fn update_key_state(&mut self, name: &str, down: bool) {
        let prev = self.key_states.insert(name.to_string(), down);
        if prev != Some(down) {
            self.mark_dirty(name);
        }
    }

    pub fn press_key_filtered(&mut self, name: &str, down: bool, repeat: bool) {
        let prev = self.key_states.get(name).copied().unwrap_or(false);
        if prev != down || (down && !repeat) {
            self.key_states.insert(name.to_string(), down);
            self.mark_dirty(name);
        }
    }

    fn mark_dirty(&mut self, name: &str) {
        if !self.dirty_keys.iter().any(|k| k == name) {
            self.dirty_keys.push(name.to_string());
        }
    }

    pub fn queue_scroll(&mut self, positive: bool, count: usize) {
        let button = if positive { "MOUSE_U" } else { "MOUSE_D" };
        for _ in 0..count {
            self.pulses.push_back(button.to_string());
        }
    }

    pub fn reset_held(&mut self, engine: &mut yu_engine::engine::Engine) {
        self.release_all_held(engine);
    }

    pub fn release_all_held(&mut self, engine: &mut yu_engine::engine::Engine) {
        self.dirty_keys.clear();
        let names: Vec<String> = self.key_states.keys().cloned().collect();
        for name in names {
            engine.set_input(&name, false);
            self.key_states.insert(name, false);
        }
        engine.set_input("MOUSE_L", false);
        engine.set_input("MOUSE_R", false);
        engine.set_input("MOUSE_M", false);
        self.pulses.clear();
        self.last_sent_cursor = None;
    }

    pub fn flush(&mut self, engine: &mut yu_engine::engine::Engine) {
        if !self.dirty_keys.is_empty() {
            let dirty = std::mem::take(&mut self.dirty_keys);
            for name in dirty {
                let down = self.key_states.get(&name).copied().unwrap_or(false);
                engine.set_input(&name, down);
            }
        }
        for pulse in self.pulses.drain(..) {
            engine.pulse_input(&pulse);
        }
        if self.mouse_moved || self.last_sent_cursor != Some(self.cursor) {
            engine.set_cursor(self.cursor.0, self.cursor.1);
            self.last_sent_cursor = Some(self.cursor);
            self.mouse_moved = false;
        }
    }
}
