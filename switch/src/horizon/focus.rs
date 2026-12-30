#[cfg(target_os = "horizon")]
mod platform;

use core::sync::atomic::AtomicBool;
use core::sync::atomic::Ordering;

#[cfg(target_os = "horizon")]
pub use platform::FocusMonitor;
use yu_nx::bindings::AppletFocusState;
use yu_nx::bindings::AppletHookType;

pub const HOOK_ON_FOCUS_STATE: u32 = AppletHookType::AppletHookType_OnFocusState as u32;
pub const HOOK_ON_RESUME: u32 = AppletHookType::AppletHookType_OnResume as u32;
pub const FOCUS_STATE_IN_FOCUS: u8 = AppletFocusState::AppletFocusState_InFocus as u8;

#[derive(Debug)]
pub struct FocusStateMachine {
    in_focus: AtomicBool,
}

impl FocusStateMachine {
    pub fn new(initial_in_focus: bool) -> Self {
        Self {
            in_focus: AtomicBool::new(initial_in_focus),
        }
    }

    pub fn apply_hook(&self, hook: u32, queried_focus_state: u8) -> bool {
        if hook != HOOK_ON_FOCUS_STATE && hook != HOOK_ON_RESUME {
            return self.is_focused();
        }
        let in_focus = if hook == HOOK_ON_RESUME {
            true
        } else {
            queried_focus_state == FOCUS_STATE_IN_FOCUS
        };
        self.in_focus.store(in_focus, Ordering::Release);
        in_focus
    }

    pub fn set_focused(&self, focused: bool) {
        self.in_focus.store(focused, Ordering::Release);
    }

    pub fn is_focused(&self) -> bool {
        self.in_focus.load(Ordering::Acquire)
    }
}

impl Default for FocusStateMachine {
    fn default() -> Self {
        Self::new(true)
    }
}
