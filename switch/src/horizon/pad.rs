use crate::gamepad::HidAnalogStickState;
use crate::gamepad::axis_events;
use crate::gamepad::button_transitions;
use crate::horizon::focus::FocusStateMachine;
use crate::horizon::touch::TouchScreen;

#[cfg(target_os = "horizon")]
const HID_NPAD_STYLE_SET_STANDARD: u32 = 0x1f;
#[cfg(target_os = "horizon")]
const PAD_ANY_SINGLE_PLAYER_MASK: u64 = (1u64 << 0) | (1u64 << 32);

#[repr(C)]
#[derive(Clone, Copy, Default)]
pub struct PadState {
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

pub trait PadIo {
    fn update(&mut self, state: &mut PadState);
}

pub struct PadInput {
    pub(crate) state: PadState,
    io: Box<dyn PadIo>,
}

impl PadInput {
    pub fn with_io(io: Box<dyn PadIo>) -> Self {
        Self {
            state: PadState::default(),
            io,
        }
    }

    pub fn update(&mut self) -> PadFrame {
        self.io.update(&mut self.state);
        PadFrame {
            buttons: button_transitions(self.state.buttons_cur, self.state.buttons_old),
            axes: axis_events(&self.state.sticks),
        }
    }
}

pub struct PadFrame {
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
    focus: FocusStateMachine,
    #[cfg(target_os = "horizon")]
    focus_monitor: crate::horizon::focus::FocusMonitor,
    platform_poll: Box<dyn FnMut() -> bool>,
}

impl InputDevices {
    pub fn with_parts(
        touch: TouchScreen,
        pad: PadInput,
        initial_focused: bool,
        applet_main_loop: impl FnMut() -> bool + 'static,
    ) -> Self {
        Self {
            touch,
            pad,
            focus: FocusStateMachine::new(initial_focused),
            #[cfg(target_os = "horizon")]
            focus_monitor: crate::horizon::focus::FocusMonitor::new(),
            platform_poll: Box::new(applet_main_loop),
        }
    }

    pub fn focus_machine(&self) -> &FocusStateMachine {
        &self.focus
    }

    pub fn poll(&mut self) -> InputSnapshot {
        #[cfg(target_os = "horizon")]
        self.focus.set_focused(self.focus_monitor.is_focused());
        let quit = !(self.platform_poll)();
        self.poll_with(quit)
    }

    pub fn poll_with(&mut self, quit: bool) -> InputSnapshot {
        if !self.focus.is_focused() {
            self.pad.state.buttons_old = self.pad.state.buttons_cur;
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

#[cfg(target_os = "horizon")]
mod platform {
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
}

#[cfg(target_os = "horizon")]
pub use platform::LibnxPadIo;
