mod cursor;
mod dialog;
pub(crate) mod geometry;
mod state;

use std::ffi::c_void;
use std::num::NonZeroIsize;

use raw_window_handle::RawDisplayHandle;
use raw_window_handle::RawWindowHandle;
use raw_window_handle::Win32WindowHandle;
use raw_window_handle::WindowsDisplayHandle;
use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::BLACK_BRUSH;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::Graphics::Gdi::GetMonitorInfoW;
use windows_sys::Win32::Graphics::Gdi::GetStockObject;
use windows_sys::Win32::Graphics::Gdi::HBRUSH;
use windows_sys::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY;
use windows_sys::Win32::Graphics::Gdi::MONITORINFO;
use windows_sys::Win32::Graphics::Gdi::MonitorFromPoint;
use windows_sys::Win32::Graphics::Gdi::UpdateWindow;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOD_ALT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOD_CONTROL;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOD_NOREPEAT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::RegisterHotKey;
use windows_sys::Win32::UI::WindowsAndMessaging::AppendMenuW;
use windows_sys::Win32::UI::WindowsAndMessaging::CS_DBLCLKS;
use windows_sys::Win32::UI::WindowsAndMessaging::CS_HREDRAW;
use windows_sys::Win32::UI::WindowsAndMessaging::CS_VREDRAW;
use windows_sys::Win32::UI::WindowsAndMessaging::CreateWindowExW;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyCursor;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::DispatchMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::GCLP_HICON;
use windows_sys::Win32::UI::WindowsAndMessaging::GCLP_HICONSM;
use windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMenu;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR;
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;
use windows_sys::Win32::UI::WindowsAndMessaging::ICON_BIG;
use windows_sys::Win32::UI::WindowsAndMessaging::ICON_SMALL;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_ARROW;
use windows_sys::Win32::UI::WindowsAndMessaging::IDI_APPLICATION;
use windows_sys::Win32::UI::WindowsAndMessaging::LoadCursorW;
use windows_sys::Win32::UI::WindowsAndMessaging::LoadIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_SEPARATOR;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_STRING;
use windows_sys::Win32::UI::WindowsAndMessaging::MSG;
use windows_sys::Win32::UI::WindowsAndMessaging::PM_REMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::PeekMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::RegisterClassW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOW;
use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetClassLongPtrW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowTextW;
use windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::TranslateMessage;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SETICON;
use windows_sys::Win32::UI::WindowsAndMessaging::WNDCLASSW;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_OVERLAPPEDWINDOW;
pub use yu_host::dialog::DialogAnswer;

pub use crate::cursor::CursorChoice;
pub use crate::cursor::cursor_choice;
pub use crate::cursor::icon_from_rgba;
use crate::cursor::scaled_icon_from_rgba;
pub use crate::tray::TrayEventKind;
use crate::tray::WinTray;
pub use crate::window::geometry::aspect_clamped_client_size;
pub use crate::window::geometry::fit_logical_client_size;
pub use crate::window::geometry::logical_from_physical;
pub use crate::window::geometry::physical_from_logical;
pub use crate::window_proc::ClientPoint;
pub use crate::window_proc::IDM_RESET_WINDOW_SIZE;
pub use crate::window_proc::RawInputEvent;
pub(crate) use crate::window_proc::drain_events;
pub(crate) use crate::window_proc::mark_redraw_needed;
pub(crate) use crate::window_proc::push_event;
pub(crate) use crate::window_proc::set_current_cursor_handle;
pub(crate) use crate::window_proc::wnd_proc;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

pub struct WinWindow {
    hwnd: HWND,
    windowed_style: u32,
    windowed_exstyle: u32,
    windowed_rect: RECT,
    pub fullscreen: bool,
    pub maximized: bool,
    pub last_logical_size: (u32, u32),
    frame_resizeable: bool,
    frame_max_btn: bool,
    pub tray_hidden: bool,
    cursor_visible: bool,
    system_cursor_kind: i64,
    custom_cursor: HCURSOR,
    cursor_normal: HCURSOR,
    cursor_click: HCURSOR,
    app_icons: Vec<HICON>,
    pub app_active: bool,
    cursor_cache_key: (i64, isize, i64),
    cursor_source_normal: Option<(u32, u32, Vec<u8>)>,
    cursor_source_click: Option<(u32, u32, Vec<u8>)>,
    custom_cursor_dims: (u32, u32, u32, u32),
    custom_cursor_rgba_hash: u64,
    pub tray: WinTray,
    last_dpi: u32,
}

pub const HOTKEY_SHOW_GAME: i32 = 0x5246;

impl WinWindow {
    pub fn create(title: &str, game_w: u32, game_h: u32) -> Self {
        // SAFETY: Win32 window creation uses valid class name, wide title buffer, monitor info and stack RECT/MSG
        // structures.
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let hinstance = GetModuleHandleW(std::ptr::null());
            let class_name = wide("EuphoriaWinWindowClass");
            let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            set_current_cursor_handle(arrow as isize);
            let wc = WNDCLASSW {
                style: CS_HREDRAW | CS_VREDRAW | CS_DBLCLKS,
                lpfnWndProc: Some(wnd_proc),
                cbClsExtra: 0,
                cbWndExtra: 0,
                hInstance: hinstance,
                hIcon: LoadIconW(std::ptr::null_mut(), IDI_APPLICATION),
                hCursor: arrow,
                hbrBackground: GetStockObject(BLACK_BRUSH) as HBRUSH,
                lpszMenuName: std::ptr::null(),
                lpszClassName: class_name.as_ptr(),
            };
            let _ = RegisterClassW(&wc);

            let style = WS_OVERLAPPEDWINDOW;
            let exstyle: u32 = 0;
            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..std::mem::zeroed()
            };
            let _ = GetMonitorInfoW(monitor, &mut mi);
            let dpi = GetDpiForSystem().max(96);
            let target_client_w = physical_from_logical((game_w * 5 / 4).max(1024).max(1), dpi) as i32;
            let target_client_h = physical_from_logical((game_h * 5 / 4).max(768).max(1), dpi) as i32;
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: target_client_w,
                bottom: target_client_h,
            };
            let _ = AdjustWindowRectExForDpi(&mut rect, style, 0, exstyle, dpi);
            let outer_w = rect.right - rect.left;
            let outer_h = rect.bottom - rect.top;
            let work_w = mi.rcWork.right - mi.rcWork.left;
            let work_h = mi.rcWork.bottom - mi.rcWork.top;
            let (final_w, final_h) = if outer_w > work_w - 40 || outer_h > work_h - 60 {
                let ratio = (game_w.max(1)) as f64 / (game_h.max(1)) as f64;
                let avail_w = (work_w - 80).max(320) as f64;
                let avail_h = (work_h - 100).max(240) as f64;
                let cw = avail_w.min(avail_h * ratio);
                let ch = cw / ratio;
                let mut r = RECT {
                    left: 0,
                    top: 0,
                    right: cw.round() as i32,
                    bottom: ch.round() as i32,
                };
                let _ = AdjustWindowRectExForDpi(&mut r, style, 0, exstyle, dpi);
                ((r.right - r.left).max(64), (r.bottom - r.top).max(48))
            } else {
                (outer_w, outer_h)
            };
            let x = mi.rcWork.left + (work_w - final_w) / 2;
            let y = mi.rcWork.top + (work_h - final_h) / 2;
            let title_w = wide(title);
            let hwnd = CreateWindowExW(
                exstyle,
                class_name.as_ptr(),
                title_w.as_ptr(),
                style,
                x,
                y,
                final_w,
                final_h,
                std::ptr::null_mut(),
                std::ptr::null_mut(),
                hinstance,
                std::ptr::null(),
            );
            assert!(!hwnd.is_null(), "CreateWindowExW failed");
            // SAFETY: hwnd is the newly created valid window handle; Ctrl+Alt+E is registered for our restore shortcut.
            if RegisterHotKey(hwnd, HOTKEY_SHOW_GAME, MOD_CONTROL | MOD_ALT | MOD_NOREPEAT, 0x45) == 0 {
                log::warn!("RegisterHotKey(Ctrl+Alt+E) failed; hotkey unavailable");
            }
            let sys_menu = GetSystemMenu(hwnd, 0);
            if !sys_menu.is_null() {
                AppendMenuW(sys_menu, MF_SEPARATOR, 0, std::ptr::null());
                AppendMenuW(
                    sys_menu,
                    MF_STRING,
                    IDM_RESET_WINDOW_SIZE as usize,
                    wide("初始化窗口大小").as_ptr(),
                );
            }
            let _ = ShowWindow(hwnd, SW_HIDE);

            let mut cur_rect = std::mem::zeroed::<RECT>();
            let _ = GetWindowRect(hwnd, &mut cur_rect);
            Self {
                hwnd,
                windowed_style: style,
                windowed_exstyle: exstyle,
                windowed_rect: cur_rect,
                fullscreen: false,
                maximized: false,
                last_logical_size: (1024, 768),
                frame_resizeable: true,
                frame_max_btn: false,
                tray_hidden: false,
                cursor_visible: true,
                system_cursor_kind: 0,
                custom_cursor: std::ptr::null_mut(),
                cursor_normal: std::ptr::null_mut(),
                cursor_click: std::ptr::null_mut(),
                app_icons: Vec::new(),
                app_active: true,
                cursor_cache_key: (-999, -999, -999),
                cursor_source_normal: None,
                cursor_source_click: None,
                custom_cursor_dims: (0, 0, 0, 0),
                custom_cursor_rgba_hash: 0,
                tray: WinTray::new(hwnd),
                last_dpi: dpi,
            }
        }
    }

    pub(crate) fn set_app_icon_rgba(&mut self, rgba: &[u8], width: u32, height: u32) {
        // SAFETY: app_icons holds only HICON handles owned by WinWindow that are each destroyed once.
        unsafe {
            for icon in self.app_icons.drain(..) {
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
            let big = scaled_icon_from_rgba(rgba, width, height, 32);
            let small = scaled_icon_from_rgba(rgba, width, height, 16);
            let extra = scaled_icon_from_rgba(rgba, width, height, 48);
            if !big.is_null() {
                SendMessageW(self.hwnd, WM_SETICON, ICON_BIG as usize, big as isize);
                SetClassLongPtrW(self.hwnd, GCLP_HICON, big as isize);
            }
            if !small.is_null() {
                SendMessageW(self.hwnd, WM_SETICON, ICON_SMALL as usize, small as isize);
                SetClassLongPtrW(self.hwnd, GCLP_HICONSM, small as isize);
            }
            if !extra.is_null() {
                self.app_icons.push(extra);
            }
            self.app_icons.extend([big, small]);
        }
    }

    pub(crate) fn show_initial_window(&mut self) {
        // SAFETY: self.hwnd is a valid window handle owned by WinWindow during initial show.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = UpdateWindow(self.hwnd);
            self.focus_window();
        }
    }
    pub(crate) fn hwnd_c_void(&self) -> *mut c_void {
        self.hwnd.cast::<c_void>()
    }

    pub(crate) fn surface_handles(&self) -> (RawDisplayHandle, RawWindowHandle) {
        let hwnd = NonZeroIsize::new(self.hwnd as isize).expect("hwnd non-zero");
        (
            RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
            RawWindowHandle::Win32(Win32WindowHandle::new(hwnd)),
        )
    }

    pub(crate) fn warp_cursor_client(&self, x: i32, y: i32) {
        // SAFETY: self.hwnd is a valid window handle and pt points to a stack POINT buffer.
        unsafe {
            let mut pt = POINT { x, y };
            if ClientToScreen(self.hwnd, &mut pt) != 0 {
                SetCursorPos(pt.x, pt.y);
            }
        }
    }

    pub fn set_title(&self, title: &str) {
        // SAFETY: wide(title) produces a NUL-terminated UTF-16 buffer that stays alive for the duration of
        // SetWindowTextW.
        unsafe {
            let _ = SetWindowTextW(self.hwnd, wide(title).as_ptr());
        }
    }

    pub(crate) fn request_redraw(&self) {
        mark_redraw_needed();
    }

    pub fn apply_toggle_maximize(&mut self) {
        if self.is_maximized() {
            self.set_maximized(false);
        } else {
            self.set_maximized(true);
        }
    }

    pub fn poll_events(&mut self) -> Vec<RawInputEvent> {
        // SAFETY: msg is a stack MSG buffer zero-initialized with correct size and passed by pointer to
        // PeekMessageW/TranslateMessage/DispatchMessageW.
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    push_event(RawInputEvent::Quit);
                    continue;
                }

                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        drain_events()
    }

    pub fn pump_once(&mut self) {
        let _ = self.poll_events();
    }
}

impl Drop for WinWindow {
    fn drop(&mut self) {
        // SAFETY: hwnd and HOTKEY_SHOW_GAME match the registration in WinWindow::create.
        unsafe {
            let _ = windows_sys::Win32::UI::Input::KeyboardAndMouse::UnregisterHotKey(self.hwnd, HOTKEY_SHOW_GAME);
        }
        self.tray.remove_icon();
        self.force_cursor_visible();
        if !self.custom_cursor.is_null() {
            // SAFETY: self.custom_cursor is checked for null and is an owned HCURSOR handle no longer referenced by the
            // window.
            unsafe {
                DestroyCursor(self.custom_cursor);
            }
        }
        // SAFETY: cursor_normal and cursor_click are owned HCURSOR handles destroyed once in Drop and set to null.
        unsafe {
            if !self.cursor_normal.is_null() {
                DestroyCursor(self.cursor_normal);
            }
            if !self.cursor_click.is_null() {
                DestroyCursor(self.cursor_click);
            }
            for icon in self.app_icons.drain(..) {
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
        }
        // SAFETY: self.hwnd is the live window handle owned by WinWindow being destroyed once on drop.
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}
