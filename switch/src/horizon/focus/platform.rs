use core::ffi::c_void;
use core::ptr::null_mut;
use std::sync::Arc;

use yu_nx::bindings::AppletHookCookie;
use yu_nx::bindings::AppletHookType;
use yu_nx::bindings::appletGetFocusState;
use yu_nx::bindings::appletHook;
use yu_nx::bindings::appletUnhook;

use crate::horizon::focus::FocusStateMachine;
use crate::horizon::focus::HOOK_ON_FOCUS_STATE;

unsafe extern "C" fn focus_hook(hook: AppletHookType, param: *mut c_void) {
    if hook != AppletHookType::AppletHookType_OnFocusState && hook != AppletHookType::AppletHookType_OnResume
        || param.is_null()
    {
        return;
    }
    // SAFETY: appletHook passes the registered param pointer to callbacks; it points into the
    // Arc<FocusStateMachine> kept alive by FocusMonitor for the duration of registration.
    let machine = unsafe { &*(param.cast::<FocusStateMachine>()) };
    // SAFETY: appletGetFocusState takes no arguments and is safe to call from applet hooks.
    let state = unsafe { appletGetFocusState() };
    machine.apply_hook(hook as u32, state as u8);
}

pub struct FocusMonitor {
    cookie: Box<AppletHookCookie>,
    machine: Arc<FocusStateMachine>,
    installed: bool,
}

// SAFETY: cookie registration is fixed on the heap and callbacks only write atomics inside machine.
unsafe impl Send for FocusMonitor {}

impl FocusMonitor {
    pub fn new() -> Self {
        let machine = Arc::new(FocusStateMachine::new(true));
        let param = Arc::as_ptr(&machine) as *mut FocusStateMachine;
        let mut cookie = Box::new(AppletHookCookie {
            next: null_mut(),
            callback: None,
            param: null_mut(),
        });
        // SAFETY: appletGetFocusState takes no arguments and is safe on the main thread.
        let initial = unsafe { appletGetFocusState() };
        machine.apply_hook(HOOK_ON_FOCUS_STATE, initial as u8);
        // SAFETY: cookie is heap-allocated and kept in self.cookie until Drop unhooks; param outlives the hook.
        unsafe {
            appletHook(&mut *cookie, Some(focus_hook), param.cast());
        }
        Self {
            cookie,
            machine,
            installed: true,
        }
    }

    pub fn is_focused(&self) -> bool {
        self.machine.is_focused()
    }
}

impl Drop for FocusMonitor {
    fn drop(&mut self) {
        if self.installed {
            // SAFETY: cookie was registered with appletHook and is only unhooked once here before storage is freed.
            unsafe {
                appletUnhook(&mut *self.cookie);
            }
        }
    }
}

impl Default for FocusMonitor {
    fn default() -> Self {
        Self::new()
    }
}
