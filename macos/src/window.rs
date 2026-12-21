use std::cell::RefCell;
use std::sync::Mutex;

use objc2::AnyThread;
use objc2::DefinedClass;
use objc2::MainThreadMarker;
use objc2::MainThreadOnly;
use objc2::define_class;
use objc2::msg_send;
use objc2::rc::Retained;
use objc2::runtime::AnyObject;
use objc2::runtime::ProtocolObject;
use objc2::sel;
use objc2_app_kit::NSAlert;
use objc2_app_kit::NSAlertFirstButtonReturn;
use objc2_app_kit::NSAlertStyle;
use objc2_app_kit::NSApplication;
use objc2_app_kit::NSApplicationActivationPolicy;
use objc2_app_kit::NSApplicationDelegate;
use objc2_app_kit::NSBackingStoreType;
use objc2_app_kit::NSBitmapImageRep;
use objc2_app_kit::NSColor;
use objc2_app_kit::NSControlStateValueOn;
use objc2_app_kit::NSCursor;
use objc2_app_kit::NSEvent;
use objc2_app_kit::NSEventMask;
use objc2_app_kit::NSEventModifierFlags;
use objc2_app_kit::NSEventType;
use objc2_app_kit::NSImage;
use objc2_app_kit::NSMenu;
use objc2_app_kit::NSMenuItem;
use objc2_app_kit::NSModalResponse;
use objc2_app_kit::NSOpenPanel;
use objc2_app_kit::NSRequestUserAttentionType;
use objc2_app_kit::NSScreen;
use objc2_app_kit::NSStatusBar;
use objc2_app_kit::NSStatusItem;
use objc2_app_kit::NSTextField;
use objc2_app_kit::NSTrackingArea;
use objc2_app_kit::NSTrackingAreaOptions;
use objc2_app_kit::NSWindow;
use objc2_app_kit::NSWindowButton;
use objc2_app_kit::NSWindowDelegate;
use objc2_app_kit::NSWindowStyleMask;
use objc2_foundation::NSData;
use objc2_foundation::NSDate;
use objc2_foundation::NSDefaultRunLoopMode;
use objc2_foundation::NSNotification;
use objc2_foundation::NSObject;
use objc2_foundation::NSObjectProtocol;
use objc2_foundation::NSPoint;
use objc2_foundation::NSRect;
use objc2_foundation::NSSize;
use objc2_foundation::NSString;
use objc2_foundation::ns_string;
use objc2_quartz_core::CAMetalLayer;

#[repr(C)]
struct CGPoint {
    x: f64,
    y: f64,
}

#[link(name = "CoreGraphics", kind = "framework")]
// SAFETY: CoreGraphics C ABI accepts a CGPoint by value and returns a status code.
unsafe extern "C" {
    fn CGWarpMouseCursorPosition(new_cursor_position: CGPoint) -> i32;
}

use crate::input::vk;
use crate::paths;

pub const WINDOW_TITLE: &str = "Euphoria HD";

#[derive(Clone, Copy, Debug)]
pub struct WindowPoint {
    pub x: f64,
    pub y_from_top: f64,
}

pub enum RawInputEvent {
    Quit,
    Key {
        keycode: u16,
        down: bool,
        repeat: bool,
    },
    MouseMoved {
        point: WindowPoint,
    },
    MouseButton {
        button_number: i64,
        down: bool,
        point: WindowPoint,
    },
    Scroll {
        delta_y: f64,
    },
    FullscreenToggle,
    FocusLost,
    FocusGained,
    HostMinimizeButton,
    HostZoomToggle,
    ResetWindowSize,
    MinimizedChanged(bool),
    FullscreenChanged(bool),
    ReopenRequested,
    TrayMenuCommand(i64),
}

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

fn push_event(event: RawInputEvent) {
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
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let mut flags = DelegateFlags::default();
        flags.mouse_inside = true;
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
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject init selector is valid on the allocated receiver and matches the superclass ABI.
        unsafe { msg_send![super(this), init] }
    }
}

define_class!(
    #[unsafe(super(NSObject))]
    #[thread_kind = MainThreadOnly]
    #[ivars = ()]
    pub struct TrayMenuTarget;

    // SAFETY: TrayMenuTarget only handles NSMenuItem callbacks on the main thread.
    unsafe impl NSObjectProtocol for TrayMenuTarget {}

    impl TrayMenuTarget {
        #[unsafe(method(trayMenuItemClicked:))]
        fn tray_menu_item_clicked(&self, sender: &AnyObject) {
            // SAFETY: NSMenuItem tag getter takes no arguments and returns NSInteger (isize on 64-bit).
            let tag: isize = unsafe { msg_send![sender, tag] };
            if tag != 0 {
                push_event(RawInputEvent::TrayMenuCommand(tag as i64));
            }
        }
    }
);

impl TrayMenuTarget {
    fn new(mtm: MainThreadMarker) -> Retained<Self> {
        let this = Self::alloc(mtm).set_ivars(());
        // SAFETY: NSObject init selector is valid on the allocated receiver and matches the superclass ABI.
        unsafe { msg_send![super(this), init] }
    }
}

pub struct DialogAnswer {
    pub button: u8,
    pub text: Option<String>,
}

pub struct MacWindow {
    mtm: MainThreadMarker,
    window: Retained<NSWindow>,
    delegate: Retained<WindowDelegate>,
    layer: Retained<CAMetalLayer>,
    #[allow(dead_code)]
    app_delegate: Retained<AppDelegate>,
    tray_target: Retained<TrayMenuTarget>,
    status_item: Option<Retained<NSStatusItem>>,
    tracking_area: Option<Retained<NSTrackingArea>>,
    windowed_content_size: (f64, f64),
    cursor_hidden: bool,
    cursor_kind: i64,
    cursor_custom: Option<(u32, u32, Vec<u8>)>,
    custom_script_cursor: Option<Retained<NSCursor>>,
    cursor_normal: Option<Retained<NSCursor>>,
    cursor_click: Option<Retained<NSCursor>>,
    swallowed_keys: std::collections::BTreeSet<u16>,
    pending_warp_echo: Option<WindowPoint>,
}

impl MacWindow {
    pub fn create(title: &str, game_w: u32, game_h: u32) -> Self {
        let mtm = MainThreadMarker::new().expect("NSWindow must be created on the main thread");
        let app = NSApplication::sharedApplication(mtm);
        app.setActivationPolicy(NSApplicationActivationPolicy::Regular);

        let app_delegate = AppDelegate::new(mtm);
        app.setDelegate(Some(ProtocolObject::from_ref(&*app_delegate)));
        install_main_menu(mtm, &app, title, &app_delegate);

        let (width, height) = initial_content_size(game_w, game_h, mtm);
        let content_rect = NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(width, height));
        let style = NSWindowStyleMask::Titled
            | NSWindowStyleMask::Closable
            | NSWindowStyleMask::Miniaturizable
            | NSWindowStyleMask::Resizable;

        // SAFETY: NSWindow initializer selector matches the AppKit Objective-C ABI signature.
        let window = unsafe {
            NSWindow::initWithContentRect_styleMask_backing_defer(
                NSWindow::alloc(mtm),
                content_rect,
                style,
                NSBackingStoreType::Buffered,
                false,
            )
        };
        // SAFETY: NSWindow setReleasedWhenClosed takes a BOOL and window lifetime is managed by Retained.
        unsafe { window.setReleasedWhenClosed(false) };
        window.setTitle(&NSString::from_str(title));
        window.setOpaque(true);
        window.setBackgroundColor(Some(&NSColor::blackColor()));
        window.setAcceptsMouseMovedEvents(true);
        window.setContentMinSize(NSSize::new(160.0, 120.0));
        window.setContentAspectRatio(NSSize::new(0.0, 0.0));
        window.setContentResizeIncrements(NSSize::new(1.0, 1.0));
        window.center();

        let delegate = WindowDelegate::new(mtm);
        window.setDelegate(Some(ProtocolObject::from_ref(&*delegate)));

        // SAFETY: delegate is retained by MacWindow and target/action selectors are implemented on WindowDelegate.
        unsafe {
            if let Some(main_menu) = app.mainMenu()
                && let Some(window_menu_item) = main_menu.itemAtIndex(2)
                && let Some(window_menu) = window_menu_item.submenu()
                && let Some(min_item) = window_menu.itemAtIndex(0)
            {
                min_item.setTarget(Some(&delegate));
                min_item.setAction(Some(sel!(hostMinimizeClicked:)));
                if let Some(zoom_item) = window_menu.itemAtIndex(1) {
                    zoom_item.setTarget(Some(&delegate));
                    zoom_item.setAction(Some(sel!(hostZoomClicked:)));
                }
            }

            if let Some(button) = window.standardWindowButton(NSWindowButton::MiniaturizeButton) {
                button.setTarget(Some(&delegate));
                button.setAction(Some(sel!(hostMinimizeClicked:)));
            }
            if let Some(button) = window.standardWindowButton(NSWindowButton::ZoomButton) {
                button.setTarget(Some(&delegate));
                button.setAction(Some(sel!(hostZoomClicked:)));
            }
        }

        if let Some(main_menu) = app.mainMenu()
            && let Some(app_menu_item) = main_menu.itemAtIndex(0)
            && let Some(app_menu) = app_menu_item.submenu()
        {
            app_menu.insertItem_atIndex(&NSMenuItem::separatorItem(mtm), 2);
            // SAFETY: NSMenuItem initializer selector matches AppKit ABI.
            let reset_item = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(mtm),
                    ns_string!("Reset Window Size"),
                    Some(sel!(resetWindowSize)),
                    ns_string!(""),
                )
            };
            // SAFETY: delegate is retained by MacWindow and implements resetWindowSize.
            unsafe { reset_item.setTarget(Some(&delegate)) };
            app_menu.insertItem_atIndex(&reset_item, 3);
        }

        let layer = CAMetalLayer::new();
        let mut tracking_area = None;
        if let Some(view) = window.contentView() {
            view.setWantsLayer(true);
            view.setLayer(Some(&layer));
            let opts = NSTrackingAreaOptions::MouseEnteredAndExited
                | NSTrackingAreaOptions::InVisibleRect
                | NSTrackingAreaOptions::ActiveAlways
                | NSTrackingAreaOptions::CursorUpdate;
            // SAFETY: view and delegate live on the main thread; InVisibleRect tracks view bounds automatically.
            let ta = unsafe {
                NSTrackingArea::initWithRect_options_owner_userInfo(
                    NSTrackingArea::alloc(),
                    view.bounds(),
                    opts,
                    Some(&delegate),
                    None,
                )
            };
            view.addTrackingArea(&ta);
            tracking_area = Some(ta);
        }
        CURRENT_WINDOW_PTR.with(|c| c.set(Retained::as_ptr(&window) as *mut NSWindow));

        let window_ptr = Retained::as_ptr(&window) as usize;
        WINDOW_RESET_TARGET.with(|cell| *cell.borrow_mut() = Some((window_ptr, (width, height))));

        window.makeKeyAndOrderFront(None);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);

        Self {
            mtm,
            window,
            delegate,
            layer,
            app_delegate,
            tray_target: TrayMenuTarget::new(mtm),
            status_item: None,
            tracking_area,
            windowed_content_size: (width, height),
            cursor_hidden: false,
            cursor_kind: 0,
            cursor_custom: None,
            custom_script_cursor: None,
            cursor_normal: None,
            cursor_click: None,
            swallowed_keys: std::collections::BTreeSet::new(),
            pending_warp_echo: None,
        }
    }

    pub fn layer(&self) -> Retained<CAMetalLayer> {
        self.layer.clone()
    }

    pub fn content_view_ptr(&self) -> *mut std::ffi::c_void {
        self.window.contentView().map_or(std::ptr::null_mut(), |view| {
            Retained::as_ptr(&view) as *mut std::ffi::c_void
        })
    }

    pub fn backing_size(&self) -> (u32, u32) {
        let Some(view) = self.window.contentView() else {
            return (1280, 960);
        };
        let bounds = view.convertRectToBacking(view.bounds());
        (
            (bounds.size.width.round() as u32).max(1),
            (bounds.size.height.round() as u32).max(1),
        )
    }

    pub fn view_size_points(&self) -> (f64, f64) {
        let Some(view) = self.window.contentView() else {
            return (1280.0, 960.0);
        };
        let bounds = view.bounds();
        (bounds.size.width.max(1.0), bounds.size.height.max(1.0))
    }

    pub fn client_size(&self) -> (u32, u32) {
        let (w, h) = self.view_size_points();
        (w.round() as u32, h.round() as u32)
    }

    pub fn window_title(&self) -> String {
        self.window.title().to_string()
    }

    pub fn set_window_title(&self, title: &str) {
        if self.window.title().to_string() != title {
            self.window.setTitle(&NSString::from_str(title));
        }
    }

    pub fn set_title(&self, title: &str) {
        self.set_window_title(title);
    }

    pub fn is_minimized(&self) -> bool {
        self.window.isMiniaturized() || !self.window.isVisible()
    }

    pub fn is_maximized(&self) -> bool {
        self.window.isZoomed()
    }

    pub fn is_foreground(&self) -> bool {
        let app = NSApplication::sharedApplication(self.mtm);
        app.isActive() && self.window.isVisible() && !self.window.isMiniaturized()
    }

    pub fn fullscreen_flag(&self) -> bool {
        self.is_fullscreen()
    }

    pub fn outer_pos(&self) -> (i64, i64) {
        let frame = self.window.frame();
        let main_h = NSScreen::mainScreen(self.mtm).map_or(0.0, |s| s.frame().size.height);
        (frame.origin.x.round() as i64, (main_h - frame.origin.y - frame.size.height).round() as i64)
    }

    pub fn set_client_size(&mut self, width: u32, height: u32) {
        if width == 0 || height == 0 || self.is_fullscreen() {
            return;
        }
        self.windowed_content_size = (f64::from(width), f64::from(height));
        WINDOW_RESET_TARGET.with(|cell| *cell.borrow_mut() = Some((Retained::as_ptr(&self.window) as usize, self.windowed_content_size)));
        self.window.setContentSize(NSSize::new(f64::from(width), f64::from(height)));
    }

    pub fn reset_to_default_size(&mut self) {
        if self.is_fullscreen() {
            self.toggle_fullscreen();
        }
        self.set_client_size(1024, 768);
        self.window.center();
    }

    pub fn move_to(&mut self, x: i64, y: i64) {
        if self.is_fullscreen() {
            return;
        }
        let frame = self.window.frame();
        let main_h = NSScreen::mainScreen(self.mtm).map_or(0.0, |s| s.frame().size.height);
        let origin = NSPoint::new(x as f64, main_h - y as f64 - frame.size.height);
        self.window.setFrameOrigin(origin);
    }

    pub fn set_maximized(&mut self, on: bool) {
        if self.is_fullscreen() {
            return;
        }
        if self.window.isZoomed() != on {
            if let Some(button) = self.window.standardWindowButton(NSWindowButton::ZoomButton) {
                // SAFETY: temporary action override is restored on the next line.
                unsafe { button.setAction(Some(sel!(zoom:))) };
                self.window.zoom(None);
                // SAFETY: restoring the original hostZoomClicked: action on our own zoom button.
                unsafe { button.setAction(Some(sel!(hostZoomClicked:))) };
            } else {
                self.window.zoom(None);
            }
        }
    }

    pub fn apply_toggle_maximize(&mut self) {
        let next = !self.window.isZoomed();
        self.set_maximized(next);
    }

    pub fn focus_window(&self) {
        if self.window.isMiniaturized() {
            self.window.deminiaturize(None);
        }
        self.window.makeKeyAndOrderFront(None);
        let app = NSApplication::sharedApplication(self.mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }

    pub fn flash_window(&self, count: i64, _timeout_ms: i64) {
        let app = NSApplication::sharedApplication(self.mtm);
        if count != 0 {
            app.requestUserAttention(NSRequestUserAttentionType::InformationalRequest);
        }
    }

    pub fn apply_minimize_mode(&mut self, mode: i64) {
        match mode {
            0 => self.restore_from_minimize(),
            2 => {
                if self.is_fullscreen() {
                    self.toggle_fullscreen();
                }
                self.window.miniaturize(None);
            }
            _ => {
                if self.is_fullscreen() {
                    self.toggle_fullscreen();
                }
                self.window.miniaturize(None);
            }
        }
    }

    pub fn restore_from_minimize(&self) {
        self.window.deminiaturize(None);
        self.window.makeKeyAndOrderFront(None);
        let app = NSApplication::sharedApplication(self.mtm);
        #[allow(deprecated)]
        app.activateIgnoringOtherApps(true);
    }

    pub fn minimize_to_dock(&self) {
        self.window.miniaturize(None);
    }

    pub fn is_fullscreen(&self) -> bool {
        self.window.styleMask().contains(NSWindowStyleMask::FullScreen)
    }

    pub fn set_fullscreen(&self, on: bool) {
        if self.is_fullscreen() != on {
            self.window.toggleFullScreen(None);
        }
    }

    pub fn toggle_fullscreen(&self) {
        self.window.toggleFullScreen(None);
    }

    pub fn install_builtin_cursors(&mut self, normal_png: Option<&[u8]>, click_png: Option<&[u8]>) {
        let make_hotspot = |png: &[u8], hx: f64, hy: f64| -> Option<Retained<NSCursor>> {
            // SAFETY: NSData dataWithBytes_length copies `png.len()` bytes from a valid slice pointer.
            let data = unsafe { NSData::dataWithBytes_length(png.as_ptr() as *const std::ffi::c_void, png.len()) };
            let img = NSImage::initWithData(NSImage::alloc(), &data)?;
            let size = img.size();
            if size.width <= 0.0 || size.height <= 0.0 {
                return None;
            }
            img.setSize(NSSize::new(size.width * 0.5, size.height * 0.5));
            Some(NSCursor::initWithImage_hotSpot(NSCursor::alloc(), &img, NSPoint::new(hx * 0.5, hy * 0.5)))
        };
        if let Some(png) = normal_png
            && let Some(cur) = make_hotspot(png, 11.0, 6.0)
        {
            self.cursor_normal = Some(cur);
        }
        if let Some(png) = click_png
            && let Some(cur) = make_hotspot(png, 24.0, 12.0)
        {
            self.cursor_click = Some(cur);
        }
    }

    pub fn update_cursor(
        &mut self,
        visible: bool,
        kind: i64,
        custom: Option<&(u32, u32, Vec<u8>, u32, u32)>,
        click_state: bool,
    ) {
        let inside = self.cursor_in_client();

        if !visible {
            CURRENT_CURSOR.with(|c| *c.borrow_mut() = None);
            if !self.cursor_hidden {
                NSCursor::hide();
                self.cursor_hidden = true;
            }
            return;
        }
        if self.cursor_hidden {
            NSCursor::unhide();
            self.cursor_hidden = false;
        }

        let mut target: Option<Retained<NSCursor>> = None;
        if let Some((w, h, rgba, hx, hy)) = custom {
            let changed = match &self.cursor_custom {
                Some((cw, ch, cbuf)) => cw != w || ch != h || cbuf != rgba,
                None => true,
            };
            if changed {
                let img = nsimage_from_rgba(*w, *h, rgba);
                self.cursor_custom = Some((*w, *h, rgba.clone()));
                self.custom_script_cursor = img.map(|img| {
                    NSCursor::initWithImage_hotSpot(NSCursor::alloc(), &img, NSPoint::new(f64::from(*hx), f64::from(*hy)))
                });
            }
            target = self.custom_script_cursor.clone();
        } else {
            self.cursor_custom = None;
            self.custom_script_cursor = None;
        }

        if target.is_none() && click_state {
            target = self.cursor_click.clone();
        }
        if target.is_none() {
            if kind == 1 {
                target = Some(NSCursor::IBeamCursor());
            } else {
                target = self.cursor_normal.clone();
            }
        }

        CURRENT_CURSOR.with(|c| *c.borrow_mut() = target.clone());
        if inside {
            if let Some(cur) = target {
                cur.set();
            } else {
                NSCursor::arrowCursor().set();
            }
        }
        self.cursor_kind = kind;
    }

    pub fn force_cursor_visible(&mut self) {
        if self.cursor_hidden {
            NSCursor::unhide();
            self.cursor_hidden = false;
        }
    }

    pub fn poll_events(&mut self) -> Vec<RawInputEvent> {
        self.pump_once();
        EVENT_QUEUE.with(|queue| std::mem::take(&mut *queue.borrow_mut()))
    }

    pub fn pump_once(&mut self) {
        self.drain_appkit_events();
    }

    fn drain_appkit_events(&mut self) {
        let app = NSApplication::sharedApplication(self.mtm);
        loop {
            let event = app.nextEventMatchingMask_untilDate_inMode_dequeue(
                NSEventMask::Any,
                Some(&NSDate::distantPast()),
                // SAFETY: NSDefaultRunLoopMode is a valid global NSString constant for the duration of the call.
                unsafe { NSDefaultRunLoopMode },
                true,
            );
            let Some(event) = event else { break };
            if !self.translate_event(&event) {
                app.sendEvent(&event);
            }
        }

        let (close, fullscreen, minimize, zoom, reset_size) = {
            let mut flags = self.delegate.ivars().lock().unwrap_or_else(|e| e.into_inner());
            let out = (
                flags.close_requested,
                flags.fullscreen_requested,
                flags.minimize_requested,
                flags.zoom_requested,
                flags.reset_size_requested,
            );
            flags.close_requested = false;
            flags.fullscreen_requested = false;
            flags.minimize_requested = false;
            flags.zoom_requested = false;
            flags.reset_size_requested = false;
            out
        };
        if close {
            push_event(RawInputEvent::Quit);
        }
        if fullscreen {
            push_event(RawInputEvent::FullscreenToggle);
        }
        if minimize {
            push_event(RawInputEvent::HostMinimizeButton);
        }
        if zoom {
            push_event(RawInputEvent::HostZoomToggle);
        }
        if reset_size {
            push_event(RawInputEvent::ResetWindowSize);
        }

        let (min_ev, fs_ev, focus_ev) = {
            let mut flags = self.delegate.ivars().lock().unwrap_or_else(|e| e.into_inner());
            (flags.minimized_event.take(), flags.fullscreen_event.take(), flags.focus_event.take())
        };
        if let Some(m) = min_ev {
            push_event(RawInputEvent::MinimizedChanged(m));
        }
        if let Some(f) = fs_ev {
            push_event(RawInputEvent::FullscreenChanged(f));
        }
        if let Some(f) = focus_ev {
            push_event(if f { RawInputEvent::FocusGained } else { RawInputEvent::FocusLost });
        }
    }

    fn show_popup_menu(&mut self, menu: &NSMenu) -> Option<i64> {
        menu.setAutoenablesItems(false);
        let location = NSEvent::mouseLocation();
        let shown = menu.popUpMenuPositioningItem_atLocation_inView(None, location, None);
        if !shown {
            return None;
        }
        let codes = self.take_tray_menu_codes();
        codes.into_iter().next()
    }

    pub fn show_engine_menu(
        &mut self,
        root_id: &[u8],
        items: &[yu_gfx::MenuItemInfo],
        mut children_of: impl FnMut(&[u8]) -> Vec<yu_gfx::MenuItemInfo>,
    ) -> Option<i64> {
        if items.is_empty() {
            return None;
        }
        let menu = self.build_menu(items, root_id, &mut children_of, 0);
        self.show_popup_menu(&menu)
    }

    fn build_menu(
        &self,
        items: &[yu_gfx::MenuItemInfo],
        _parent_id: &[u8],
        children_of: &mut impl FnMut(&[u8]) -> Vec<yu_gfx::MenuItemInfo>,
        depth: usize,
    ) -> Retained<NSMenu> {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(self.mtm), ns_string!("Menu"));
        menu.setAutoenablesItems(false);
        for (idx, entry) in items.iter().enumerate() {
            if entry.is_separator {
                menu.addItem(&NSMenuItem::separatorItem(self.mtm));
                continue;
            }
            let label = localized_menu_label(&entry.name, &entry.id);
            // SAFETY: NSMenuItem initializer selector matches AppKit Objective-C ABI.
            let mi = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(self.mtm),
                    &NSString::from_str(&label),
                    Some(sel!(trayMenuItemClicked:)),
                    ns_string!(""),
                )
            };
            let tag: isize = if entry.code != 0 { entry.code as isize } else { -(10_000 + idx as isize) };
            mi.setTag(tag);
            if entry.has_children && depth < 8 {
                let sub_items = children_of(&entry.id);
                if !sub_items.is_empty() {
                    let sub = self.build_menu(&sub_items, &entry.id, children_of, depth + 1);
                    mi.setSubmenu(Some(&sub));
                }
            } else if entry.code != 0 {
                // SAFETY: tray_target is retained by MacWindow and implements trayMenuItemClicked:.
                unsafe { mi.setTarget(Some(&self.tray_target)) };
            }
            mi.setEnabled(entry.enabled);
            if entry.check {
                mi.setState(NSControlStateValueOn);
            }
            menu.addItem(&mi);
        }
        menu
    }

    pub fn take_tray_menu_codes(&self) -> Vec<i64> {
        EVENT_QUEUE.with(|queue| {
            let mut queue = queue.borrow_mut();
            let mut codes = Vec::new();
            let mut rest = Vec::with_capacity(queue.len());
            for event in queue.drain(..) {
                match event {
                    RawInputEvent::TrayMenuCommand(code) => codes.push(code),
                    other => rest.push(other),
                }
            }
            *queue = rest;
            codes
        })
    }

    pub fn sync_tray(
        &mut self,
        enabled: bool,
        tooltip: &str,
        items: &[yu_gfx::MenuItemInfo],
        children_of: &dyn Fn(&[u8]) -> Vec<yu_gfx::MenuItemInfo>,
        icon_png: Option<&[u8]>,
    ) {
        if !enabled {
            if let Some(item) = self.status_item.take() {
                NSStatusBar::systemStatusBar().removeStatusItem(&item);
            }
            return;
        }

        let status_bar = NSStatusBar::systemStatusBar();
        let item = match self.status_item.clone() {
            Some(existing) => existing,
            None => {
                let created = status_bar.statusItemWithLength(-1.0);
                self.status_item = Some(created.clone());
                created
            }
        };

        if let Some(button) = item.button(self.mtm) {
            let tip = if tooltip.is_empty() { WINDOW_TITLE } else { tooltip };
            button.setToolTip(Some(&NSString::from_str(tip)));
            let image = icon_png
                .and_then(|png| {
                    // SAFETY: NSData dataWithBytes_length copies `png.len()` bytes from a valid slice pointer.
                    let data = unsafe { NSData::dataWithBytes_length(png.as_ptr() as *const std::ffi::c_void, png.len()) };
                    NSImage::initWithData(NSImage::alloc(), &data)
                })
                .or_else(|| {
                    NSImage::imageWithSystemSymbolName_accessibilityDescription(
                        ns_string!("gamecontroller"),
                        Some(ns_string!("Euphoria")),
                    )
                });
            if let Some(img) = image {
                img.setSize(NSSize::new(18.0, 18.0));
                button.setImage(Some(&img));
            } else {
                button.setTitle(ns_string!("Euphoria"));
            }
        }

        let menu = self.build_menu_sync(items, ns_string!("TrayMenu"), children_of, 0);
        item.setMenu(Some(&menu));
    }

    fn build_menu_sync(
        &self,
        items: &[yu_gfx::MenuItemInfo],
        title: &NSString,
        children_of: &dyn Fn(&[u8]) -> Vec<yu_gfx::MenuItemInfo>,
        depth: usize,
    ) -> Retained<NSMenu> {
        let menu = NSMenu::initWithTitle(NSMenu::alloc(self.mtm), title);
        menu.setAutoenablesItems(false);
        for (idx, entry) in items.iter().enumerate() {
            if entry.is_separator {
                menu.addItem(&NSMenuItem::separatorItem(self.mtm));
                continue;
            }
            let label = localized_menu_label(&entry.name, &entry.id);
            // SAFETY: NSMenuItem initializer selector matches AppKit Objective-C ABI.
            let mi = unsafe {
                NSMenuItem::initWithTitle_action_keyEquivalent(
                    NSMenuItem::alloc(self.mtm),
                    &NSString::from_str(&label),
                    Some(sel!(trayMenuItemClicked:)),
                    ns_string!(""),
                )
            };
            let tag: isize = if entry.code != 0 { entry.code as isize } else { -(10_000 + idx as isize) };
            mi.setTag(tag);
            if entry.has_children && depth < 8 {
                let sub_items = children_of(&entry.id);
                if !sub_items.is_empty() {
                    let sub = self.build_menu_sync(&sub_items, ns_string!("Submenu"), children_of, depth + 1);
                    mi.setSubmenu(Some(&sub));
                }
            } else {
                // SAFETY: tray_target is retained by MacWindow and implements trayMenuItemClicked:.
                unsafe { mi.setTarget(Some(&self.tray_target)) };
            }
            mi.setEnabled(entry.enabled);
            if entry.check {
                mi.setState(NSControlStateValueOn);
            }
            menu.addItem(&mi);
        }
        menu
    }

    fn translate_event(&mut self, event: &NSEvent) -> bool {
        let kind = event.r#type();
        match kind {
            NSEventType::KeyDown => {
                let keycode = event.keyCode();
                let modifiers = event.modifierFlags();
                let command = modifiers.contains(NSEventModifierFlags::Command);
                if command {
                    return false;
                }
                if self.swallowed_keys.contains(&keycode) {
                    return true;
                }
                let repeat = event.isARepeat();
                push_event(RawInputEvent::Key { keycode, down: true, repeat });
                false
            }
            NSEventType::KeyUp => {
                let keycode = event.keyCode();
                if self.swallowed_keys.remove(&keycode) {
                    return true;
                }
                if event.modifierFlags().contains(NSEventModifierFlags::Command) && keycode == vk::ANSI_Q {
                    return false;
                }
                push_event(RawInputEvent::Key { keycode, down: false, repeat: false });
                false
            }
            NSEventType::FlagsChanged => {
                let keycode = event.keyCode();
                let modifiers = event.modifierFlags();
                if self.swallowed_keys.contains(&keycode) && !modifiers.contains(NSEventModifierFlags::Option) {
                    self.swallowed_keys.remove(&keycode);
                    return true;
                }
                let down = match keycode {
                    vk::CONTROL | vk::RIGHT_CONTROL => modifiers.contains(NSEventModifierFlags::Control),
                    vk::SHIFT | vk::RIGHT_SHIFT => modifiers.contains(NSEventModifierFlags::Shift),
                    vk::OPTION | vk::RIGHT_OPTION => modifiers.contains(NSEventModifierFlags::Option),
                    _ => return false,
                };
                push_event(RawInputEvent::Key { keycode, down, repeat: false });
                true
            }
            NSEventType::LeftMouseDown | NSEventType::LeftMouseUp => {
                let point = self.point_in_view(event);
                push_event(RawInputEvent::MouseButton {
                    button_number: 0,
                    down: kind == NSEventType::LeftMouseDown,
                    point,
                });
                false
            }
            NSEventType::RightMouseDown | NSEventType::RightMouseUp => {
                let point = self.point_in_view(event);
                push_event(RawInputEvent::MouseButton {
                    button_number: 1,
                    down: kind == NSEventType::RightMouseDown,
                    point,
                });
                false
            }
            NSEventType::OtherMouseDown | NSEventType::OtherMouseUp => {
                let point = self.point_in_view(event);
                push_event(RawInputEvent::MouseButton {
                    button_number: event.buttonNumber() as i64,
                    down: kind == NSEventType::OtherMouseDown,
                    point,
                });
                false
            }
            NSEventType::MouseMoved | NSEventType::LeftMouseDragged | NSEventType::RightMouseDragged => {
                let point = self.point_in_view(event);
                if let Some(echo) = self.pending_warp_echo.take()
                    && (echo.x - point.x).abs() <= 1.5
                    && (echo.y_from_top - point.y_from_top).abs() <= 1.5
                {
                    return true;
                }
                self.pending_warp_echo = None;
                push_event(RawInputEvent::MouseMoved { point });
                false
            }
            NSEventType::ScrollWheel => {
                let dy = event.scrollingDeltaY();
                let dy = if dy == 0.0 { event.deltaY() } else { dy };
                if dy != 0.0 {
                    push_event(RawInputEvent::Scroll { delta_y: dy });
                }
                true
            }
            _ => false,
        }
    }

    fn point_in_view(&self, event: &NSEvent) -> WindowPoint {
        match self.window.contentView() {
            Some(view) => {
                let p = view.convertPoint_fromView(event.locationInWindow(), None);
                let b = view.bounds();
                WindowPoint {
                    x: p.x - b.origin.x,
                    y_from_top: b.origin.y + b.size.height - p.y,
                }
            }
            None => {
                let p = event.locationInWindow();
                WindowPoint {
                    x: p.x,
                    y_from_top: -p.y,
                }
            }
        }
    }

    pub fn cursor_in_client(&self) -> bool {
        if !self.window.isVisible() || self.window.isMiniaturized() {
            return false;
        }
        let Some(view) = self.window.contentView() else {
            return false;
        };
        let screen_pt = NSEvent::mouseLocation();
        let win_pt = self
            .window
            .convertRectFromScreen(NSRect::new(screen_pt, NSSize::new(0.0, 0.0)))
            .origin;
        let p = view.convertPoint_fromView(win_pt, None);
        let b = view.bounds();
        p.x >= b.origin.x && p.x < b.origin.x + b.size.width && p.y >= b.origin.y && p.y < b.origin.y + b.size.height
    }

    pub fn warp_cursor_to_game(&mut self, gx: i64, gy: i64, game_w: u32, game_h: u32) {
        let Some(view) = self.window.contentView() else {
            return;
        };
        let (vw, vh) = (view.bounds().size.width, view.bounds().size.height);
        if vw <= 0.0 || vh <= 0.0 || game_w == 0 || game_h == 0 {
            return;
        }
        let (wx, y_top) = crate::input::game_point_to_window(gx, gy, vw, vh, game_w, game_h);
        let b = view.bounds();
        let local = NSPoint::new(b.origin.x + wx, b.origin.y + vh - y_top);
        // SAFETY: NSView convertPoint:toView:nil converts a view-local point to window base coordinates.
        let win_point = unsafe { msg_send![&*view, convertPoint: local, toView: std::ptr::null_mut::<AnyObject>()] };
        let screen_rect = self.window.convertRectToScreen(NSRect::new(win_point, NSSize::new(0.0, 0.0)));
        let main_h = NSScreen::mainScreen(self.mtm).map_or(0.0, |s| s.frame().size.height);
        let cg_point = CGPoint {
            x: screen_rect.origin.x,
            y: main_h - screen_rect.origin.y,
        };
        self.pending_warp_echo = Some(WindowPoint { x: wx, y_from_top: y_top });
        // SAFETY: CoreGraphics accepts an arbitrary CGPoint and does not dereference caller pointers.
        unsafe { CGWarpMouseCursorPosition(cg_point) };
    }

    pub fn pick_game_data_dir(&self) -> Option<std::path::PathBuf> {
        let panel = NSOpenPanel::openPanel(self.mtm);
        panel.setTitle(Some(&NSString::from_str("Select Euphoria Game Folder")));
        panel.setPrompt(Some(&NSString::from_str("Open")));
        panel.setMessage(Some(&NSString::from_str(
            "Select the game folder containing pac/ (with .ypf files) or ysbin/. You can also select the pac folder itself.",
        )));
        panel.setCanChooseDirectories(true);
        panel.setCanChooseFiles(false);
        panel.setAllowsMultipleSelection(false);
        if panel.runModal() != 1 {
            return None;
        }
        let urls = panel.URLs();
        let first = urls.firstObject()?;
        let path_str = first.path()?.to_string();
        let mut picked = std::path::PathBuf::from(path_str);
        if picked.file_name().is_some_and(|n| n == "pac")
            && picked.is_dir()
            && let Some(parent) = picked.parent()
        {
            picked = parent.to_path_buf();
        }
        let normalized = paths::normalize_game_dir(&picked);
        if paths::is_game_data_dir(&normalized) {
            Some(normalized)
        } else {
            self.present_alert(
                "Game Data Not Found",
                &format!(
                    "The selected folder ({}) does not contain pac/*.ypf or unpacked game data directories (ysbin, cg, ...).",
                    picked.display()
                ),
            );
            None
        }
    }

    pub fn present_alert(&self, title: &str, message: &str) {
        let hidden = self.is_minimized();
        if hidden {
            self.window.orderFrontRegardless();
        }
        let alert = NSAlert::new(self.mtm);
        alert.setAlertStyle(NSAlertStyle::Warning);
        alert.setMessageText(&NSString::from_str(title));
        alert.setInformativeText(&NSString::from_str(message));
        alert.runModal();
    }

    pub fn present_dialog(&self, request: &yu_vm::dialog::DialogRequest) -> DialogAnswer {
        self.present_dialog_with_tunnel(request, None)
    }

    pub fn present_dialog_with_tunnel(
        &self,
        request: &yu_vm::dialog::DialogRequest,
        tunnel: Option<&yu_format::text::TunnelTable>,
    ) -> DialogAnswer {
        let mtm = self.mtm;
        let decode = |bytes: &[u8], origin: &[u8]| -> String {
            if let Some(t) = tunnel {
                let (chars, _) = yu_format::text::TextCodec::with_tunnel(yu_format::Codec::Cp932, t).decode_lossy(bytes);
                return chars.into_iter().collect();
            }
            request
                .codec
                .decode(bytes, origin)
                .unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
        };
        let caption = decode(&request.caption, b"dialog-caption");
        let text = decode(&request.text, b"dialog-text");
        let hidden = self.is_minimized();
        if hidden {
            self.window.orderFrontRegardless();
            let app = NSApplication::sharedApplication(mtm);
            #[allow(deprecated)]
            app.activateIgnoringOtherApps(true);
        }

        let alert = NSAlert::new(mtm);
        alert.setAlertStyle(match request.icon {
            yu_vm::dialog::DialogIcon::Error => NSAlertStyle::Critical,
            yu_vm::dialog::DialogIcon::Warning => NSAlertStyle::Warning,
            _ => NSAlertStyle::Informational,
        });
        alert.setMessageText(&NSString::from_str(&caption));
        alert.setInformativeText(&NSString::from_str(&text));

        let labels: [&str; 3] = match request.buttons {
            yu_vm::dialog::DialogButtons::Ok => ["OK", "", ""],
            yu_vm::dialog::DialogButtons::OkCancel => ["OK", "Cancel", ""],
            yu_vm::dialog::DialogButtons::YesNo => ["Yes", "No", ""],
            yu_vm::dialog::DialogButtons::YesNoCancel => ["Yes", "No", "Cancel"],
        };
        for label in labels {
            if !label.is_empty() {
                alert.addButtonWithTitle(&NSString::from_str(label));
            }
        }

        let field = if request.input {
            let default_text = decode(&request.default_input, b"dialog-input");
            let field = NSTextField::textFieldWithString(&NSString::from_str(&default_text), mtm);
            field.setFrame(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(280.0, 24.0)));
            alert.setAccessoryView(Some(&field));
            Some(field)
        } else {
            None
        };

        let response: NSModalResponse = alert.runModal();
        let button = if response < NSAlertFirstButtonReturn {
            request.default_button.max(1).min(request.buttons.count())
        } else {
            let index = (response - NSAlertFirstButtonReturn).max(0) as u8;
            index.saturating_add(1).min(request.buttons.count().max(1))
        };
        let text = field.map(|f| f.stringValue().to_string());
        DialogAnswer { button, text }
    }
}

impl Drop for MacWindow {
    fn drop(&mut self) {
        self.force_cursor_visible();
        self.sync_tray(false, "", &[], &|_| Vec::new(), None);
        WINDOW_RESET_TARGET.with(|cell| *cell.borrow_mut() = None);
        CURRENT_WINDOW_PTR.with(|c| c.set(std::ptr::null_mut()));
        CURRENT_CURSOR.with(|c| *c.borrow_mut() = None);
        if let Some(ta) = self.tracking_area.take()
            && let Some(view) = self.window.contentView()
        {
            view.removeTrackingArea(&ta);
        }
    }
}

fn cp932_to_string(bytes: &[u8]) -> String {
    yu_format::Codec::Cp932
        .decode(bytes, b"menu-label")
        .unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
}

fn localized_menu_label(raw: &[u8], id: &[u8]) -> String {
    let text = cp932_to_string(raw);
    match text.as_str() {
        "元のサイズに戻す(&R)" => "恢复初始窗口大小(&R)".to_string(),
        "閉じる(&C)" => "关闭(&C)".to_string(),
        "終了" => "退出".to_string(),
        "終了(&X)" => "退出(&X)".to_string(),
        "バージョン情報" => "关于 Euphoria HD".to_string(),
        _ if text.trim().is_empty() => String::from_utf8_lossy(id).into_owned(),
        _ => text.replace("(&", " (").replace('&', ""),
    }
}

fn nsimage_from_rgba(w: u32, h: u32, rgba: &[u8]) -> Option<Retained<NSImage>> {
    let surface = yu_render::core::Surface { width: w, height: h, rgba: rgba.to_vec() };
    let png = yu_render::core::png::png_bytes(&surface).ok()?;
    // SAFETY: NSData dataWithBytes_length copies the encoded PNG bytes.
    let data = unsafe { NSData::dataWithBytes_length(png.as_ptr() as *const std::ffi::c_void, png.len()) };
    let rep = NSBitmapImageRep::imageRepWithData(&data)?;
    let img = NSImage::initWithSize(NSImage::alloc(), NSSize::new(f64::from(w), f64::from(h)));
    img.addRepresentation(&rep);
    Some(img)
}

fn initial_content_size(game_w: u32, game_h: u32, mtm: MainThreadMarker) -> (f64, f64) {
    let game_w = game_w.max(1) as f64;
    let game_h = game_h.max(1) as f64;
    let visible = NSScreen::mainScreen(mtm)
        .map_or(NSRect::new(NSPoint::new(0.0, 0.0), NSSize::new(1440.0, 900.0)), |s| s.visibleFrame());
    let max_w = (visible.size.width - 80.0).max(320.0);
    let max_h = (visible.size.height - 120.0).max(240.0);
    let mut scale = (1280.0 / game_w).min(960.0 / game_h);
    scale = scale.min(max_w / game_w).min(max_h / game_h).min(1.5);
    (game_w * scale, game_h * scale)
}

fn install_main_menu(mtm: MainThreadMarker, app: &NSApplication, app_title: &str, app_delegate: &Retained<AppDelegate>) {
    unsafe fn make_item(
        mtm: MainThreadMarker,
        title: &str,
        action: Option<objc2::runtime::Sel>,
        key: &str,
    ) -> Retained<NSMenuItem> {
        // SAFETY: AppKit NSMenuItem initializer selector matches Objective-C ABI.
        unsafe {
            NSMenuItem::initWithTitle_action_keyEquivalent(
                NSMenuItem::alloc(mtm),
                &NSString::from_str(title),
                action,
                &NSString::from_str(key),
            )
        }
    }

    let main_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("MainMenu"));

    let app_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), &NSString::from_str(app_title));
    // SAFETY: NSMenuItem and NSMenu selector calls use valid main-thread objects.
    unsafe {
        app_menu.addItem(&make_item(mtm, "Hide", Some(sel!(hide:)), "h"));
        let hide_others = make_item(mtm, "Hide Others", Some(sel!(hideOtherApplications:)), "h");
        hide_others.setKeyEquivalentModifierMask(NSEventModifierFlags::Command | NSEventModifierFlags::Option);
        app_menu.addItem(&hide_others);
        app_menu.addItem(&NSMenuItem::separatorItem(mtm));
        let quit_item = make_item(mtm, &format!("Quit {app_title}"), Some(sel!(quitRequested:)), "q");
        quit_item.setTarget(Some(app_delegate));
        app_menu.addItem(&quit_item);
    }
    // SAFETY: NSMenuItem initializer selector matches AppKit ABI.
    let app_item = unsafe { make_item(mtm, "", None, "") };
    app_item.setSubmenu(Some(&app_menu));
    main_menu.addItem(&app_item);

    let edit_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("Edit"));
    // SAFETY: NSMenuItem initializer selector matches AppKit ABI.
    unsafe {
        edit_menu.addItem(&make_item(mtm, "Undo", Some(sel!(undo:)), "z"));
        edit_menu.addItem(&make_item(mtm, "Redo", Some(sel!(redo:)), "Z"));
        edit_menu.addItem(&NSMenuItem::separatorItem(mtm));
        edit_menu.addItem(&make_item(mtm, "Cut", Some(sel!(cut:)), "x"));
        edit_menu.addItem(&make_item(mtm, "Copy", Some(sel!(copy:)), "c"));
        edit_menu.addItem(&make_item(mtm, "Paste", Some(sel!(paste:)), "v"));
        edit_menu.addItem(&make_item(mtm, "Select All", Some(sel!(selectAll:)), "a"));
    }
    // SAFETY: NSMenuItem initializer selector matches AppKit ABI.
    let edit_item = unsafe { make_item(mtm, "", None, "") };
    edit_item.setSubmenu(Some(&edit_menu));
    main_menu.addItem(&edit_item);

    let window_menu = NSMenu::initWithTitle(NSMenu::alloc(mtm), ns_string!("Window"));
    // SAFETY: NSMenuItem initializer selector matches AppKit ABI.
    unsafe {
        window_menu.addItem(&make_item(mtm, "Minimize", Some(sel!(performMiniaturize:)), "m"));
        window_menu.addItem(&make_item(mtm, "Zoom", Some(sel!(performZoom:)), ""));
        window_menu.addItem(&NSMenuItem::separatorItem(mtm));
    }
    // SAFETY: NSMenuItem initializer selector matches AppKit ABI.
    let window_item = unsafe { make_item(mtm, "", None, "") };
    window_item.setSubmenu(Some(&window_menu));
    main_menu.addItem(&window_item);

    app.setMainMenu(Some(&main_menu));
    app.setWindowsMenu(Some(&window_menu));
}

pub fn mouse_button_name(button_number: i64) -> &'static str {
    match button_number {
        0 => "MOUSE_L",
        1 => "MOUSE_R",
        _ => "MOUSE_M",
    }
}
