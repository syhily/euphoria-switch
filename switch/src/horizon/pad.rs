use crate::horizon::focus::FocusMonitor;
use crate::horizon::touch::TouchScreen;

const HID_NPAD_STYLE_SET_STANDARD: u32 = 0x1f;
const PAD_ANY_SINGLE_PLAYER_MASK: u64 = (1u64 << 0) | (1u64 << 32);
pub(crate) const PHYSICAL_BUTTONS: [(u8, u64); 17] = [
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
pub(crate) struct HidAnalogStickState {
    pub x: i32,
    pub y: i32,
}

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub(crate) struct PadState {
    pub id_mask: u8,
    pub active_id_mask: u8,
    pub read_handheld: bool,
    pub active_handheld: bool,
    pub style_set: u32,
    pub attributes: u32,
    pub buttons_cur: u64,
    pub buttons_old: u64,
    pub sticks: [HidAnalogStickState; 2],
    pub gc_triggers: [u32; 2],
}

const _: () = assert!(core::mem::size_of::<PadState>() == 56);
const _: () = assert!(core::mem::offset_of!(PadState, buttons_cur) == 16);
const _: () = assert!(core::mem::offset_of!(PadState, sticks) == 32);

#[link(name = "nx")]
unsafe extern "C" {
    fn padConfigureInput(max_players: u32, style_set: u32);
    fn padInitializeWithMask(pad: *mut PadState, mask: u64);
    fn padUpdate(pad: *mut PadState);
    fn appletMainLoop() -> bool;
}

pub(crate) struct PadInput {
    pad: PadState,
}

impl PadInput {
    pub(crate) fn new() -> Self {
        let mut pad = PadState::default();
        unsafe {
            // SAFETY: matches the original C host configuration: single player, standard controller style.
            padConfigureInput(1, HID_NPAD_STYLE_SET_STANDARD);
            padInitializeWithMask(&mut pad, PAD_ANY_SINGLE_PLAYER_MASK);
        }
        Self { pad }
    }

    pub(crate) fn update(&mut self) -> InputFrame {
        unsafe {
            // SAFETY: pad is initialized via padInitializeWithMask and owned by self.
            padUpdate(&mut self.pad);
        }
        InputFrame {
            buttons: button_transitions(self.pad.buttons_cur, self.pad.buttons_old),
            axes: axis_events(&self.pad.sticks),
        }
    }
}

impl Default for PadInput {
    fn default() -> Self {
        Self::new()
    }
}

pub(crate) fn button_transitions(held: u64, previous: u64) -> Vec<(u8, bool)> {
    let mut buttons = Vec::new();
    for &(slot, mask) in &PHYSICAL_BUTTONS {
        if mask != 0 && (held ^ previous) & mask != 0 {
            buttons.push((slot, held & mask != 0));
        }
    }
    buttons
}

pub(crate) fn axis_events(sticks: &[HidAnalogStickState; 2]) -> Vec<(u8, f32)> {
    let mut axes = Vec::with_capacity(4);
    for (axis, raw) in [
        (5u8, sticks[0].x),
        (6u8, -sticks[0].y),
        (7u8, -sticks[1].y),
        (8u8, sticks[1].x),
    ] {
        let clamped = raw.clamp(-32768, 32767);
        let raw_i16 = clamped as i16;
        if raw_i16.abs() >= 8000 {
            let value = if raw_i16 < 0 {
                f32::from(raw_i16) / 32768.0
            } else {
                f32::from(raw_i16) / 32767.0
            };
            axes.push((axis, value));
        } else {
            axes.push((axis, 0.0));
        }
    }
    axes
}

pub(crate) struct InputFrame {
    pub buttons: Vec<(u8, bool)>,
    pub axes: Vec<(u8, f32)>,
}

pub struct InputSnapshot {
    pub buttons: Vec<(u8, bool)>,
    pub axes: Vec<(u8, f32)>,
    pub touch: Option<(f32, f32)>,
    pub quit: bool,
    pub suspended: bool,
}

pub struct InputDevices {
    touch: TouchScreen,
    pad: PadInput,
    focus: FocusMonitor,
}

impl InputDevices {
    pub fn new() -> Self {
        Self {
            touch: TouchScreen::new(),
            pad: PadInput::new(),
            focus: FocusMonitor::new(),
        }
    }

    pub fn poll(&mut self) -> InputSnapshot {
        let quit = !unsafe {
            // SAFETY: polls libnx applet message loop once per frame; safe on the main thread.
            appletMainLoop()
        };
        let focused = self.focus.is_focused();
        if !focused {
            self.pad.pad.buttons_old = 0;
            return InputSnapshot {
                buttons: Vec::new(),
                axes: Vec::new(),
                touch: None,
                quit,
                suspended: true,
            };
        }
        let frame = self.pad.update();
        InputSnapshot {
            buttons: frame.buttons,
            axes: frame.axes,
            touch: self.touch.poll(),
            quit,
            suspended: false,
        }
    }
}

impl Default for InputDevices {
    fn default() -> Self {
        Self::new()
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use crate::horizon::pad::HidAnalogStickState;
    use crate::horizon::pad::axis_events;
    use crate::horizon::pad::button_transitions;

    #[test]
    fn l3_r3_zl_zr_emit_slots_7_8_15_16() {
        let held = (1u64 << 4) | (1u64 << 5) | (1u64 << 8) | (1u64 << 9);
        let mut events = button_transitions(held, 0);
        events.sort_unstable_by_key(|&(slot, _)| slot);
        assert_eq!(events, [(7, true), (8, true), (15, true), (16, true)]);

        let released = button_transitions(0, held);
        let mut released = released;
        released.sort_unstable_by_key(|&(slot, _)| slot);
        assert_eq!(released, [(7, false), (8, false), (15, false), (16, false)]);

        assert!(button_transitions(held, held).is_empty());
    }

    #[test]
    fn right_stick_x_is_sampled_on_axis_8_with_deadzone_and_sign() {
        let sticks = [
            HidAnalogStickState { x: 0, y: 0 },
            HidAnalogStickState { x: -16000, y: -16000 },
        ];
        let axes = axis_events(&sticks);
        assert_eq!(axes.len(), 4);
        assert_eq!(axes[2].0, 7);
        assert!(axes[2].1 > 0.4);
        assert_eq!(axes[3].0, 8);
        assert!(axes[3].1 < -0.4);

        let centered = axis_events(&[sticks[0], HidAnalogStickState { x: 4000, y: 0 }]);
        assert_eq!(centered[3], (8, 0.0));
    }
}
