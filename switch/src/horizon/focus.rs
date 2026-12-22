use core::ffi::c_void;
use core::sync::atomic::AtomicBool;
use core::sync::atomic::Ordering;
use std::sync::Arc;

const HOOK_ON_FOCUS_STATE: u32 = 0;
const HOOK_ON_RESUME: u32 = 4;
const FOCUS_STATE_IN_FOCUS: u32 = 1;

#[repr(C)]
struct AppletHookCookie {
    next: *mut AppletHookCookie,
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
    fn appletGetFocusState() -> u32;
}

unsafe extern "C" fn focus_hook(hook: u32, param: *mut c_void) {
    if hook != HOOK_ON_FOCUS_STATE && hook != HOOK_ON_RESUME || param.is_null() {
        return;
    }
    // SAFETY: libnx appletHook passes the registered `param` pointer to callbacks; it points into the `Arc<AtomicBool>`
    // kept alive by FocusMonitor.
    let flag = unsafe { &*(param.cast::<AtomicBool>()) };
    let in_focus = if hook == HOOK_ON_RESUME {
        true
    } else {
        // SAFETY: appletGetFocusState takes no arguments and is safe to call from applet hooks.
        let state = unsafe { appletGetFocusState() };
        state == FOCUS_STATE_IN_FOCUS
    };
    flag.store(in_focus, Ordering::Release);
}

pub struct FocusMonitor {
    cookie: Box<AppletHookCookie>,
    in_focus: Arc<AtomicBool>,
    installed: bool,
}

// SAFETY: `cookie` registration is fixed on the heap and callbacks only write to `AtomicBool`.
unsafe impl Send for FocusMonitor {}

impl FocusMonitor {
    pub fn new() -> Self {
        let in_focus = Arc::new(AtomicBool::new(true));
        let param = Arc::as_ptr(&in_focus) as *mut AtomicBool;
        let mut cookie = Box::new(AppletHookCookie {
            next: core::ptr::null_mut(),
            callback: None,
            param: core::ptr::null_mut(),
        });
        // SAFETY: `cookie` is heap-allocated and kept in `self.cookie` until Drop unhooks; `param` outlives the hook.
        let installed = unsafe {
            let initial = appletGetFocusState();
            in_focus.store(initial == FOCUS_STATE_IN_FOCUS, Ordering::Release);
            appletHook(&mut *cookie, Some(focus_hook), param.cast());
            true
        };
        Self {
            cookie,
            in_focus,
            installed,
        }
    }

    pub fn is_focused(&self) -> bool {
        self.in_focus.load(Ordering::Acquire)
    }
}

impl Drop for FocusMonitor {
    fn drop(&mut self) {
        if self.installed {
            // SAFETY: `cookie` was registered with appletHook and is only unhooked once here before storage is freed.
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
