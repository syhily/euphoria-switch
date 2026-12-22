use core::sync::atomic::AtomicBool;
use core::sync::atomic::Ordering;

pub const HOOK_ON_FOCUS_STATE: u32 = 0;
pub const HOOK_ON_RESUME: u32 = 4;
pub const FOCUS_STATE_IN_FOCUS: u8 = 1;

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

#[cfg(target_os = "horizon")]
mod platform {
    use core::ffi::c_void;
    use std::sync::Arc;

    use crate::horizon::focus::FocusStateMachine;

    #[repr(C)]
    struct AppletHookCookie {
        next: *mut c_void,
        callback: Option<unsafe extern "C" fn(u32, *mut c_void)>,
        param: *mut c_void,
    }

    #[link(name = "nx")]
    unsafe extern "C" {
        fn appletHook(
            cookie: *mut AppletHookCookie,
            callback: Option<unsafe extern "C" fn(u32, *mut c_void)>,
            param: *mut c_void,
        );
        fn appletUnhook(cookie: *mut AppletHookCookie);
        fn appletGetFocusState() -> u8;
    }

    unsafe extern "C" fn focus_hook(hook: u32, param: *mut c_void) {
        if hook != crate::horizon::focus::HOOK_ON_FOCUS_STATE && hook != crate::horizon::focus::HOOK_ON_RESUME
            || param.is_null()
        {
            return;
        }
        // SAFETY: appletHook passes the registered param pointer to callbacks; it points into the
        // Arc<FocusStateMachine> kept alive by FocusMonitor for the duration of registration.
        let machine = unsafe { &*(param.cast::<FocusStateMachine>()) };
        // SAFETY: appletGetFocusState takes no arguments and is safe to call from applet hooks.
        let state = unsafe { appletGetFocusState() };
        machine.apply_hook(hook, state);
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
                next: core::ptr::null_mut(),
                callback: None,
                param: core::ptr::null_mut(),
            });
            // SAFETY: appletGetFocusState takes no arguments and is safe on the main thread.
            let initial = unsafe { appletGetFocusState() };
            machine.apply_hook(crate::horizon::focus::HOOK_ON_FOCUS_STATE, initial);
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
}

#[cfg(target_os = "horizon")]
pub use platform::FocusMonitor;
