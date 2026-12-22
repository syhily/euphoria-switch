use std::cell::RefCell;
use std::sync::Mutex;

use objc2::DefinedClass;
use objc2::MainThreadMarker;
use objc2::MainThreadOnly;
use objc2::define_class;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2_app_kit::NSApplication;
use objc2_app_kit::NSApplicationDelegate;
use objc2_app_kit::NSCursor;
use objc2_app_kit::NSEvent;
use objc2_app_kit::NSWindow;
use objc2_app_kit::NSWindowDelegate;
use objc2_foundation::NSNotification;
use objc2_foundation::NSObject;
use objc2_foundation::NSObjectProtocol;
use objc2_foundation::NSRect;
use objc2_foundation::NSSize;

use crate::window::RawInputEvent;

#[derive(Default)]
pub struct DelegateFlags {
    pub mouse_inside: bool,
    pub close_requested: bool,
    pub fullscreen_requested: bool,
    pub minimize_requested: bool,
    pub zoom_requested: bool,
    pub reset_size_requested: bool,
    pub minimized_event: Option<bool>,
    pub fullscreen_event: Option<bool>,
    pub focus_event: Option<bool>,
}

thread_local! {
    static EVENT_QUEUE: RefCell<Vec<RawInputEvent>> = const { RefCell::new(Vec::new()) };
    static WINDOW_RESET_TARGET: RefCell<Option<(usize, (f64, f64))>> = const { RefCell::new(None) };
    static CURRENT_CURSOR: RefCell<Option<Retained<NSCursor>>> = const { RefCell::new(None) };
    static CURRENT_WINDOW_PTR: std::cell::Cell<*mut NSWindow> = const { std::cell::Cell::new(std::ptr::null_mut()) };
}

fn apply_current_cursor_if_inside() {
    let raw = CURRENT_WINDOW_PTR.with(std::cell::Cell::get);
    if raw.is_null() {
        return;
    }
    CURRENT_CURSOR.with(|cell| {
        if let Some(cur) = cell.borrow().as_ref() {
            cur.set();
        }
    });
}

pub fn take_filtered_events(mut pred: impl FnMut(&RawInputEvent) -> bool) -> Vec<RawInputEvent> {
    EVENT_QUEUE.with(|queue| {
        let mut queue = queue.borrow_mut();
        let mut matched = Vec::new();
        let mut rest = Vec::with_capacity(queue.len());
        for event in queue.drain(..) {
            if pred(&event) {
                matched.push(event);
            } else {
                rest.push(event);
            }
        }
        *queue = rest;
        matched
    })
}

pub(crate) fn push_event(event: RawInputEvent) {
    EVENT_QUEUE.with(|queue| queue.borrow_mut().push(event));
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = Mutex<DelegateFlags>]
    pub struct WindowDelegate;

    // SAFETY: WindowDelegate only accesses main-thread NSWindow state and a Mutex-protected flag struct.
    unsafe impl NSObjectProtocol for WindowDelegate {}

    impl WindowDelegate {
        #[unsafe(method(cursorUpdate:))]
        fn cursor_update(&self, _event: &NSEvent) {
            self.ivars().lock().unwrap_or_else(|e| e.into_inner()).mouse_inside = true;
            apply_current_cursor_if_inside();
        }

        #[unsafe(method(mouseEntered:))]
        fn mouse_entered(&self, _event: &NSEvent) {
            self.ivars().lock().unwrap_or_else(|e| e.into_inner()).mouse_inside = true;
            apply_current_cursor_if_inside();
        }

        #[unsafe(method(mouseExited:))]
        fn mouse_exited(&self, _event: &NSEvent) {
            self.ivars().lock().unwrap_or_else(|e| e.into_inner()).mouse_inside = false;
            NSCursor::arrowCursor().set();
        }

        #[unsafe(method(resetWindowSize))]
        fn reset_window_size(&self) {
            if let Some((raw_ptr, size)) = WINDOW_RESET_TARGET.with(|cell| *cell.borrow()) {
                // SAFETY: pointer is retained by MacWindow on the main thread and cleared on Drop.
                let window = unsafe { &*(raw_ptr as *const NSWindow) };
                window.setContentSize(NSSize::new(size.0, size.1));
                window.center();
            }
            self.ivars()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .reset_size_requested = true;
        }

        #[unsafe(method(hostMinimizeClicked:))]
        fn host_minimize_clicked(&self, _sender: &AnyObject) {
            self.ivars()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .minimize_requested = true;
        }

        #[unsafe(method(hostZoomClicked:))]
        fn host_zoom_clicked(&self, _sender: &AnyObject) {
            self.ivars()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .zoom_requested = true;
        }
    }

    unsafe impl NSWindowDelegate for WindowDelegate {
        #[unsafe(method(windowShouldClose:))]
        fn window_should_close(&self, _sender: &NSWindow) -> bool {
            self.ivars().lock().unwrap_or_else(|e| e.into_inner()).close_requested = true;
            false
        }

        #[unsafe(method(windowShouldZoom:toFrame:))]
        fn window_should_zoom(&self, _window: &NSWindow, _new_frame: NSRect) -> bool {
            self.ivars()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .fullscreen_requested = true;
            false
        }

        #[unsafe(method(windowDidMiniaturize:))]
        fn window_did_miniaturize(&self, _notification: &NSNotification) {
            self.ivars()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .minimized_event = Some(true);
        }

        #[unsafe(method(windowDidDeminiaturize:))]
        fn window_did_deminiaturize(&self, _notification: &NSNotification) {
            self.ivars()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .minimized_event = Some(false);
        }

        #[unsafe(method(windowDidEnterFullScreen:))]
        fn window_did_enter_fullscreen(&self, _notification: &NSNotification) {
            self.ivars()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .fullscreen_event = Some(true);
        }

        #[unsafe(method(windowDidExitFullScreen:))]
        fn window_did_exit_fullscreen(&self, _notification: &NSNotification) {
            self.ivars()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .fullscreen_event = Some(false);
        }

        #[unsafe(method(windowDidBecomeKey:))]
        fn window_did_become_key(&self, _notification: &NSNotification) {
            self.ivars()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .focus_event = Some(true);
        }

        #[unsafe(method(windowDidResignKey:))]
        fn window_did_resign_key(&self, _notification: &NSNotification) {
            self.ivars()
                .lock()
                .unwrap_or_else(|e| e.into_inner())
                .focus_event = Some(false);
        }
    }
);

impl WindowDelegate {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let flags = DelegateFlags {
            mouse_inside: true,
            ..DelegateFlags::default()
        };
        let this = Self::alloc(mtm).set_ivars(Mutex::new(flags));
        // SAFETY: NSObject init selector is valid on the allocated receiver and matches the superclass ABI.
        unsafe { msg_send![super(this), init] }
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct AppDelegate;

    // SAFETY: AppDelegate only handles application lifecycle callbacks on the main thread.
    unsafe impl NSObjectProtocol for AppDelegate {}

    unsafe impl NSApplicationDelegate for AppDelegate {
        #[unsafe(method(applicationShouldTerminateAfterLastWindowClosed:))]
        fn application_should_terminate_after_last_window_closed(&self, _sender: &NSApplication) -> bool {
            false
        }

        #[unsafe(method(applicationShouldHandleReopen:hasVisibleWindows:))]
        fn application_should_handle_reopen(&self, _sender: &NSApplication, _has_visible_windows: bool) -> bool {
            push_event(RawInputEvent::ReopenRequested);
            false
        }
    }

    impl AppDelegate {
        #[unsafe(method(quitRequested:))]
        fn quit_requested(&self, _sender: &AnyObject) {
            push_event(RawInputEvent::Quit);
        }
    }
);

impl AppDelegate {
    pub(crate) fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject init selector is valid on the allocated receiver and matches the superclass ABI.
        unsafe { msg_send![super(this), init] }
    }
}

pub(crate) fn drain_all_events() -> Vec<RawInputEvent> {
    EVENT_QUEUE.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
}

pub(crate) fn set_reset_target(raw_ptr: usize, width: f64, height: f64) {
    WINDOW_RESET_TARGET.with(|cell| *cell.borrow_mut() = Some((raw_ptr, (width, height))));
}

pub(crate) fn clear_reset_target() {
    WINDOW_RESET_TARGET.with(|cell| *cell.borrow_mut() = None);
}

pub(crate) fn set_current_window_ptr(ptr: *mut NSWindow) {
    CURRENT_WINDOW_PTR.with(|c| c.set(ptr));
}

pub(crate) fn set_current_cursor(cursor: Option<Retained<NSCursor>>) {
    CURRENT_CURSOR.with(|c| *c.borrow_mut() = cursor);
}
