pub const PHYSICAL_BUTTONS: [(u8, u64); 17] = [
    (0, 1u64 << 0),
    (1, 1u64 << 1),
    (2, 1u64 << 2),
    (3, 1u64 << 3),
    (4, 1u64 << 11),
    (5, 0),
    (6, 1u64 << 10),
    (7, 1u64 << 4),
    (8, 1u64 << 5),
    (9, 1u64 << 6),
    (10, 1u64 << 7),
    (11, 1u64 << 13),
    (12, 1u64 << 15),
    (13, 1u64 << 12),
    (14, 1u64 << 14),
    (15, 1u64 << 8),
    (16, 1u64 << 9),
];

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct HidAnalogStickState {
    pub x: i32,
    pub y: i32,
}

pub fn button_transitions(held: u64, previous: u64) -> Vec<(u8, bool)> {
    let mut buttons = Vec::new();
    for &(slot, mask) in &PHYSICAL_BUTTONS {
        if mask != 0 && (held ^ previous) & mask != 0 {
            buttons.push((slot, held & mask != 0));
        }
    }
    buttons
}

pub fn axis_events(sticks: &[HidAnalogStickState; 2]) -> Vec<(u8, f32)> {
    let mut axes = Vec::with_capacity(4);
    for (axis, raw) in [
        (5u8, sticks[0].x),
        (6u8, sticks[0].y.saturating_neg()),
        (7u8, sticks[1].y.saturating_neg()),
        (8u8, sticks[1].x),
    ] {
        let clamped = raw.clamp(-32768, 32767);
        if axis == 5 || axis == 6 {
            axes.push((axis, pointer_stick_axis(clamped)));
        } else if clamped.unsigned_abs() >= 8000 {
            let denom = if clamped < 0 { 32768.0 } else { 32767.0 };
            axes.push((axis, clamped as f32 / denom));
        } else {
            axes.push((axis, 0.0));
        }
    }
    axes
}

pub const POINTER_DEADZONE_RAW: i32 = 4200;

pub fn pointer_stick_axis(raw: i32) -> f32 {
    let mag = raw.unsigned_abs() as i32;
    if mag <= POINTER_DEADZONE_RAW {
        0.0
    } else {
        let span = if raw < 0 {
            32768.0 - POINTER_DEADZONE_RAW as f32
        } else {
            32767.0 - POINTER_DEADZONE_RAW as f32
        };
        let scaled = ((mag - POINTER_DEADZONE_RAW) as f32 / span).min(1.0);
        if raw < 0 { -scaled } else { scaled }
    }
}
