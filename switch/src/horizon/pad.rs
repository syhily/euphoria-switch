#[cfg(target_os = "horizon")]
mod platform;

#[cfg(target_os = "horizon")]
pub use platform::LibnxPadIo;
pub use yu_nx::bindings::PadState;

use crate::gamepad::axis_events;
use crate::gamepad::button_transitions;
use crate::horizon::focus::FocusStateMachine;
use crate::horizon::touch::TouchScreen;

#[cfg(target_os = "horizon")]
const PAD_ANY_SINGLE_PLAYER_MASK: u64 = (1u64 << 0) | (1u64 << 32);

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
    pub touch2: Option<(f32, f32)>,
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
                touch2: None,
                quit,
                suspended: true,
            };
        }
        let frame = self.pad.update();
        let touch = self.touch.poll_sample();
        InputSnapshot {
            buttons: frame.buttons,
            axes: frame.axes,
            touch: touch.first,
            touch2: touch.second,
            quit,
            suspended: false,
        }
    }
}
