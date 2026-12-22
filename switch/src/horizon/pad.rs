use crate::gamepad::HidAnalogStickState;
use crate::gamepad::axis_events;
use crate::gamepad::button_transitions;
use crate::horizon::focus::FocusMonitor;
use crate::horizon::touch::TouchScreen;

const HID_NPAD_STYLE_SET_STANDARD: u32 = 0x1f;
const PAD_ANY_SINGLE_PLAYER_MASK: u64 = (1u64 << 0) | (1u64 << 32);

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
