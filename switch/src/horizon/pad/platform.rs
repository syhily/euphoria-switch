use crate::horizon::pad::HID_NPAD_STYLE_SET_STANDARD;
use crate::horizon::pad::PAD_ANY_SINGLE_PLAYER_MASK;
use crate::horizon::pad::PadInput;
use crate::horizon::pad::PadIo;
use crate::horizon::pad::PadState;
use crate::horizon::touch::TouchScreen;

#[link(name = "nx")]
unsafe extern "C" {
    fn padConfigureInput(max_players: u32, style_set: u32);
    fn padInitializeWithMask(pad: *mut PadState, mask: u64);
    fn padUpdate(pad: *mut PadState);
    fn appletMainLoop() -> bool;
}

pub struct LibnxPadIo;

impl PadIo for LibnxPadIo {
    fn update(&mut self, state: &mut PadState) {
        // SAFETY: state is a live PadState initialized via padInitializeWithMask.
        unsafe { padUpdate(state) };
    }
}

impl crate::horizon::pad::InputDevices {
    pub fn new() -> Self {
        let mut pad = PadState::default();
        // SAFETY: matches the original C host configuration: single player, standard controller style.
        unsafe {
            padConfigureInput(1, HID_NPAD_STYLE_SET_STANDARD);
            padInitializeWithMask(&mut pad, PAD_ANY_SINGLE_PLAYER_MASK);
        }
        Self {
            touch: TouchScreen::new(),
            pad: PadInput {
                state: pad,
                io: Box::new(LibnxPadIo),
            },
            focus: crate::horizon::focus::FocusStateMachine::new(true),
            focus_monitor: crate::horizon::focus::FocusMonitor::new(),
            platform_poll: Box::new(|| unsafe {
                // SAFETY: polls libnx applet message loop once per frame; safe on the main thread.
                appletMainLoop()
            }),
        }
    }
}

impl Default for crate::horizon::pad::InputDevices {
    fn default() -> Self {
        Self::new()
    }
}
