use yu_nx::bindings::HidNpadStyleTag;
use yu_nx::bindings::appletMainLoop;
use yu_nx::bindings::padConfigureInput;
use yu_nx::bindings::padInitializeWithMask;
use yu_nx::bindings::padUpdate;

use crate::horizon::pad::PAD_ANY_SINGLE_PLAYER_MASK;
use crate::horizon::pad::PadInput;
use crate::horizon::pad::PadIo;
use crate::horizon::pad::PadState;
use crate::horizon::touch::TouchScreen;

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
            padConfigureInput(1, HidNpadStyleTag::HidNpadStyleSet_NpadStandard as u32);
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
