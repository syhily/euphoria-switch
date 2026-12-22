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
use windows_sys::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST;
use windows_sys::Win32::Graphics::Gdi::MONITOR_DEFAULTTOPRIMARY;
use windows_sys::Win32::Graphics::Gdi::MONITORINFO;
use windows_sys::Win32::Graphics::Gdi::MonitorFromPoint;
use windows_sys::Win32::Graphics::Gdi::MonitorFromWindow;
use windows_sys::Win32::Graphics::Gdi::UpdateWindow;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows_sys::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2;
use windows_sys::Win32::UI::HiDpi::GetDpiForSystem;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::HiDpi::SetProcessDpiAwarenessContext;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOD_ALT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOD_CONTROL;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::MOD_NOREPEAT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::RegisterHotKey;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::AppendMenuW;
use windows_sys::Win32::UI::WindowsAndMessaging::BringWindowToTop;
use windows_sys::Win32::UI::WindowsAndMessaging::CS_DBLCLKS;
use windows_sys::Win32::UI::WindowsAndMessaging::CS_HREDRAW;
use windows_sys::Win32::UI::WindowsAndMessaging::CS_VREDRAW;
use windows_sys::Win32::UI::WindowsAndMessaging::CreateWindowExW;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyCursor;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::DispatchMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::FLASHW_ALL;
use windows_sys::Win32::UI::WindowsAndMessaging::FLASHW_STOP;
use windows_sys::Win32::UI::WindowsAndMessaging::FLASHW_TIMERNOFG;
use windows_sys::Win32::UI::WindowsAndMessaging::FLASHWINFO;
use windows_sys::Win32::UI::WindowsAndMessaging::FlashWindowEx;
use windows_sys::Win32::UI::WindowsAndMessaging::GCLP_HICON;
use windows_sys::Win32::UI::WindowsAndMessaging::GCLP_HICONSM;
use windows_sys::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE;
use windows_sys::Win32::UI::WindowsAndMessaging::GWL_STYLE;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::GetSystemMenu;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongW;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR;
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;
use windows_sys::Win32::UI::WindowsAndMessaging::HWND_TOP;
use windows_sys::Win32::UI::WindowsAndMessaging::ICON_BIG;
use windows_sys::Win32::UI::WindowsAndMessaging::ICON_SMALL;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_APPSTARTING;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_ARROW;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_CROSS;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_HAND;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_HELP;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_IBEAM;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_NO;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_SIZEALL;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_SIZENESW;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_SIZENS;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_SIZENWSE;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_SIZEWE;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_UPARROW;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_WAIT;
use windows_sys::Win32::UI::WindowsAndMessaging::IDCANCEL;
use windows_sys::Win32::UI::WindowsAndMessaging::IDI_APPLICATION;
use windows_sys::Win32::UI::WindowsAndMessaging::IDNO;
use windows_sys::Win32::UI::WindowsAndMessaging::IDOK;
use windows_sys::Win32::UI::WindowsAndMessaging::IDYES;
use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
use windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed;
use windows_sys::Win32::UI::WindowsAndMessaging::LoadCursorW;
use windows_sys::Win32::UI::WindowsAndMessaging::LoadIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_APPLMODAL;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONQUESTION;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_OK;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_OKCANCEL;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_SETFOREGROUND;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_TOPMOST;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_YESNO;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_YESNOCANCEL;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_SEPARATOR;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_STRING;
use windows_sys::Win32::UI::WindowsAndMessaging::MSG;
use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;
use windows_sys::Win32::UI::WindowsAndMessaging::OpenIcon;
use windows_sys::Win32::UI::WindowsAndMessaging::PM_REMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::PeekMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::RegisterClassW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_HIDE;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_MAXIMIZE;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_MINIMIZE;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_RESTORE;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOW;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_FRAMECHANGED;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOZORDER;
use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetClassLongPtrW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetCursor;
use windows_sys::Win32::UI::WindowsAndMessaging::SetCursorPos;
use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos;
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowTextW;
use windows_sys::Win32::UI::WindowsAndMessaging::ShowCursor;
use windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::TranslateMessage;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_QUIT;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SETICON;
use windows_sys::Win32::UI::WindowsAndMessaging::WNDCLASSW;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_MAXIMIZEBOX;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_OVERLAPPEDWINDOW;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_SIZEBOX;
pub use yu_host::dialog::DialogAnswer;
use yu_vm::dialog::DialogButtons;
use yu_vm::dialog::DialogIcon;
use yu_vm::dialog::DialogRequest;

pub use crate::cursor::CursorChoice;
use crate::cursor::arrow_handle;
pub use crate::cursor::cursor_choice;
use crate::cursor::cursor_from_rgba;
use crate::cursor::hash_rgba;
pub use crate::cursor::icon_from_rgba;
use crate::cursor::scaled_cursor_bilinear;
use crate::cursor::scaled_icon_from_rgba;
use crate::input_dialog::run_input_dialog;
pub use crate::tray::TrayEventKind;
use crate::tray::WinTray;
pub use crate::window_proc::ClientPoint;
pub use crate::window_proc::IDM_RESET_WINDOW_SIZE;
pub use crate::window_proc::RawInputEvent;
pub use crate::window_proc::aspect_clamped_client_size;
pub(crate) use crate::window_proc::drain_events;
pub(crate) use crate::window_proc::drain_redraw_needed;
pub use crate::window_proc::fit_logical_client_size;
pub(crate) use crate::window_proc::logical_aspect;
pub use crate::window_proc::logical_from_physical;
pub(crate) use crate::window_proc::mark_redraw_needed;
pub use crate::window_proc::physical_from_logical;
pub(crate) use crate::window_proc::push_event;
pub(crate) use crate::window_proc::set_current_cursor_handle;
pub(crate) use crate::window_proc::set_logical_aspect;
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

    pub fn set_app_icon_rgba(&mut self, rgba: &[u8], width: u32, height: u32) {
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

    pub fn show_initial_window(&mut self) {
        // SAFETY: self.hwnd is a valid window handle owned by WinWindow during initial show.
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = UpdateWindow(self.hwnd);
            self.focus_window();
        }
    }
    pub fn hwnd_c_void(&self) -> *mut c_void {
        self.hwnd.cast::<c_void>()
    }

    pub fn surface_handles(&self) -> (RawDisplayHandle, RawWindowHandle) {
        let hwnd = NonZeroIsize::new(self.hwnd as isize).expect("hwnd non-zero");
        (
            RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
            RawWindowHandle::Win32(Win32WindowHandle::new(hwnd)),
        )
    }

    pub fn client_size(&self) -> (u32, u32) {
        // SAFETY: self.hwnd is a valid window handle and rect points to valid stack RECT storage.
        unsafe {
            let mut rect = std::mem::zeroed::<RECT>();
            if GetClientRect(self.hwnd, &mut rect) != 0 {
                return (
                    (rect.right - rect.left).max(1) as u32,
                    (rect.bottom - rect.top).max(1) as u32,
                );
            }
        }
        (1024, 768)
    }
    pub fn outer_pos(&self) -> (i64, i64) {
        // SAFETY: self.hwnd is a valid window handle and rect points to valid stack RECT storage.
        unsafe {
            let mut rect = std::mem::zeroed::<RECT>();
            if GetWindowRect(self.hwnd, &mut rect) != 0 {
                return (i64::from(rect.left), i64::from(rect.top));
            }
        }
        (0, 0)
    }
    pub fn is_minimized(&self) -> bool {
        // SAFETY: IsIconic and IsWindowVisible are called with self.hwnd which is a valid owned window handle.
        unsafe { IsIconic(self.hwnd) != 0 || self.tray_hidden || IsWindowVisible(self.hwnd) == 0 }
    }

    pub fn is_maximized(&self) -> bool {
        // SAFETY: IsZoomed is called with self.hwnd which is a valid owned window handle.
        unsafe { IsZoomed(self.hwnd) != 0 }
    }
    pub fn fullscreen_flag(&self) -> bool {
        self.fullscreen
    }
    pub fn reset_to_default_size(&mut self) {
        if self.fullscreen {
            self.set_fullscreen(false);
        }
        let (lw, lh) = logical_aspect();
        let (tw, th) = if lw > 0 && lh > 0 {
            (lw as u32, lh as u32)
        } else {
            (1024, 768)
        };
        self.set_client_size(tw, th);
        self.center_on_work_area();
    }

    pub fn center_on_work_area(&mut self) {
        // SAFETY: self.hwnd is valid and mi is a stack MONITORINFO with cbSize set to its struct size before
        // GetMonitorInfoW.
        unsafe {
            let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
            let mut mi = MONITORINFO {
                cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                ..std::mem::zeroed()
            };
            if GetMonitorInfoW(monitor, &mut mi) == 0 {
                return;
            }
            let mut rect = std::mem::zeroed::<RECT>();
            GetWindowRect(self.hwnd, &mut rect);
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            let work_w = mi.rcWork.right - mi.rcWork.left;
            let work_h = mi.rcWork.bottom - mi.rcWork.top;
            let x = mi.rcWork.left + (work_w - w).max(0) / 2;
            let y = mi.rcWork.top + (work_h - h).max(0) / 2;
            let _ = SetWindowPos(self.hwnd, HWND_TOP, x, y, w, h, SWP_NOACTIVATE | SWP_NOZORDER);
        }
    }

    pub fn client_size_logical(&self) -> (u32, u32) {
        let (cw, ch) = self.client_size();
        // SAFETY: GetDpiForWindow is called with self.hwnd which is a valid window handle.
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96);
        (logical_from_physical(cw, dpi), logical_from_physical(ch, dpi))
    }

    pub fn set_logical_position(&mut self, x: i64, y: i64) {
        let scale = self.dpi_scale();
        self.move_to((x as f64 * scale).round() as i64, (y as f64 * scale).round() as i64);
    }
    pub fn set_logical_size(&self, w: u32, h: u32) {
        set_logical_aspect(w, h);
    }

    pub fn set_client_size(&mut self, width: u32, height: u32) {
        if self.fullscreen || width == 0 || height == 0 {
            return;
        }
        // SAFETY: self.hwnd is a valid window handle and rect points to initialized stack RECT storage for
        // AdjustWindowRectExForDpi/SetWindowPos.
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd).max(96);
            let pw = physical_from_logical(width, dpi);
            let ph = physical_from_logical(height, dpi);
            let mut rect = RECT {
                left: 0,
                top: 0,
                right: pw as i32,
                bottom: ph as i32,
            };
            let style = GetWindowLongW(self.hwnd, GWL_STYLE) as u32;
            let exstyle = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            let _ = AdjustWindowRectExForDpi(&mut rect, style, 0, exstyle, dpi);
            let mut cur = std::mem::zeroed::<RECT>();
            GetWindowRect(self.hwnd, &mut cur);
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            if cur.right - cur.left == w && cur.bottom - cur.top == h {
                return;
            }
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOP,
                cur.left,
                cur.top,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
            mark_redraw_needed();
        }
    }

    pub fn take_redraw_needed(&mut self) -> bool {
        drain_redraw_needed()
    }

    pub fn check_dpi_changed(&mut self) -> bool {
        // SAFETY: GetDpiForWindow is called with self.hwnd which is a valid window handle.
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96);
        if dpi != self.last_dpi {
            self.last_dpi = dpi;
            self.rebuild_builtin_cursors();
            mark_redraw_needed();
            true
        } else {
            false
        }
    }

    pub fn move_to(&mut self, x: i64, y: i64) {
        if self.fullscreen {
            return;
        }
        // SAFETY: self.hwnd is a valid window handle for SetWindowPos.
        unsafe {
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOP,
                x as i32,
                y as i32,
                0,
                0,
                SWP_NOSIZE | SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }

    pub fn set_frame_options(&mut self, resizeable: bool, max_btn: bool) {
        if self.frame_resizeable == resizeable && self.frame_max_btn == max_btn {
            return;
        }
        self.frame_resizeable = resizeable;
        self.frame_max_btn = max_btn;
        if self.fullscreen {
            return;
        }
        // SAFETY: self.hwnd is a valid window handle for GetWindowLongW/SetWindowLongW and frame changes are applied
        // synchronously.
        unsafe {
            let mut style = GetWindowLongW(self.hwnd, GWL_STYLE) as u32;
            if resizeable {
                style |= WS_SIZEBOX;
            } else {
                style &= !WS_SIZEBOX;
            }
            if max_btn {
                style |= WS_MAXIMIZEBOX;
            } else {
                style &= !WS_MAXIMIZEBOX;
            }
            SetWindowLongPtrW(self.hwnd, GWL_STYLE, style as isize);
            let _ = SetWindowPos(
                self.hwnd,
                std::ptr::null_mut(),
                0,
                0,
                0,
                0,
                SWP_NOMOVE | SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE | SWP_FRAMECHANGED,
            );
        }
    }

    pub fn set_maximized(&mut self, on: bool) {
        if self.fullscreen {
            return;
        }
        // SAFETY: ShowWindow and SetWindowPos are called with self.hwnd which is a valid window handle owned by self.
        unsafe {
            if on {
                self.maximized = true;
                ShowWindow(self.hwnd, SW_MAXIMIZE);
            } else if self.is_maximized() {
                ShowWindow(self.hwnd, SW_RESTORE);
                self.maximized = false;
            }
        }
    }

    pub fn focus_window(&mut self) {
        // SAFETY: Foreground window handle and thread IDs are queried via Win32 and used only to restore focus to a
        // live HWND.
        unsafe {
            let fg = GetForegroundWindow();
            let cur_tid = windows_sys::Win32::System::Threading::GetCurrentThreadId();
            let fg_tid =
                windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(fg, std::ptr::null_mut());
            if fg_tid != 0 && fg_tid != cur_tid {
                windows_sys::Win32::System::Threading::AttachThreadInput(cur_tid, fg_tid, 1);
            }
            let _ = BringWindowToTop(self.hwnd);
            let _ = SetForegroundWindow(self.hwnd);

            let _ = SetFocus(self.hwnd);
            if fg_tid != 0 && fg_tid != cur_tid {
                windows_sys::Win32::System::Threading::AttachThreadInput(cur_tid, fg_tid, 0);
            }
        }
    }

    pub fn flash_window(&self, count: i64, timeout_ms: i64) {
        // SAFETY: info is a stack FLASHWINFO with cbSize and self.hwnd populated and passed by reference to
        // FlashWindowEx.
        unsafe {
            let info = FLASHWINFO {
                cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                hwnd: self.hwnd,
                dwFlags: if count == 0 {
                    FLASHW_STOP
                } else {
                    FLASHW_ALL | FLASHW_TIMERNOFG
                },
                uCount: count.unsigned_abs().min(u32::MAX as u64) as u32,
                dwTimeout: timeout_ms.clamp(0, 60_000) as u32,
            };
            let _ = FlashWindowEx(&info);
        }
    }

    pub fn warp_cursor_client(&self, x: i32, y: i32) {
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

    pub fn set_fullscreen(&mut self, on: bool) {
        if self.fullscreen == on {
            return;
        }
        // SAFETY: self.hwnd is a valid window handle whose style and placement are modified synchronously on the owning
        // thread.
        unsafe {
            if on {
                if !self.is_maximized() {
                    self.windowed_style = GetWindowLongW(self.hwnd, GWL_STYLE) as u32;
                    self.windowed_exstyle = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
                    let _ = GetWindowRect(self.hwnd, &mut self.windowed_rect);
                }
                let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO {
                    cbSize: std::mem::size_of::<MONITORINFO>() as u32,
                    ..std::mem::zeroed()
                };
                if GetMonitorInfoW(monitor, &mut mi) != 0 {
                    let _ = SetWindowLongPtrW(
                        self.hwnd,
                        GWL_STYLE,
                        ((self.windowed_style & !WS_OVERLAPPEDWINDOW) | WS_POPUP) as isize,
                    );
                    let r = mi.rcMonitor;
                    let _ = SetWindowPos(
                        self.hwnd,
                        HWND_TOP,
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_FRAMECHANGED | SWP_NOACTIVATE,
                    );
                    self.fullscreen = true;
                    self.maximized = false;
                }
            } else {
                let _ = SetWindowLongPtrW(self.hwnd, GWL_STYLE, self.windowed_style as isize);
                let _ = SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, self.windowed_exstyle as isize);
                let r = self.windowed_rect;
                let _ = SetWindowPos(
                    self.hwnd,
                    HWND_TOP,
                    r.left,
                    r.top,
                    r.right - r.left,
                    r.bottom - r.top,
                    SWP_FRAMECHANGED | SWP_NOACTIVATE,
                );
                self.fullscreen = false;
            }
        }
    }

    pub fn apply_minimize_mode(&mut self, mode: i64) {
        // SAFETY: self.hwnd is a valid window handle and minimize/restore transitions call Win32 window APIs on the
        // owning thread.
        unsafe {
            match mode {
                0 => {
                    self.tray_hidden = false;
                    self.app_active = true;
                    let _ = OpenIcon(self.hwnd);
                    let _ = ShowWindow(self.hwnd, SW_SHOW);
                    let _ = ShowWindow(self.hwnd, SW_RESTORE);
                    self.focus_window();
                }
                2 => {
                    self.tray_hidden = false;
                    if self.fullscreen {
                        self.set_fullscreen(false);
                    }
                    let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                }
                _ => {
                    if self.fullscreen {
                        self.set_fullscreen(false);
                    }
                    let _ = ShowWindow(self.hwnd, SW_MINIMIZE);
                    let _ = ShowWindow(self.hwnd, SW_HIDE);
                    self.tray_hidden = true;
                }
            }
        }
    }
    pub fn restore_from_tray_window(&mut self) {
        self.apply_minimize_mode(0);
        mark_redraw_needed();
    }

    pub fn request_redraw(&self) {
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

    pub fn install_builtin_cursors(&mut self, normal: Option<(u32, u32, Vec<u8>)>, click: Option<(u32, u32, Vec<u8>)>) {
        self.cursor_source_normal = normal;
        self.cursor_source_click = click;
        self.rebuild_builtin_cursors();
    }

    pub fn rebuild_builtin_cursors(&mut self) {
        // SAFETY: cursor_normal and cursor_click are owned HCURSOR handles created via CreateIconIndirect and nulled
        // right after DestroyCursor.
        unsafe {
            if !self.cursor_normal.is_null() {
                DestroyCursor(self.cursor_normal);
                self.cursor_normal = std::ptr::null_mut();
            }
            if !self.cursor_click.is_null() {
                DestroyCursor(self.cursor_click);
                self.cursor_click = std::ptr::null_mut();
            }
        }
        let scale = self.dpi_scale() * 0.5;
        if let Some((w, h, rgba)) = &self.cursor_source_normal {
            let hc = scaled_cursor_bilinear(rgba, *w, *h, scale, 11.0, 6.0);
            if !hc.is_null() {
                self.cursor_normal = hc;
            }
        }
        if let Some((w, h, rgba)) = &self.cursor_source_click {
            let hc = scaled_cursor_bilinear(rgba, *w, *h, scale, 24.0, 12.0);
            if !hc.is_null() {
                self.cursor_click = hc;
            }
        }
        self.cursor_cache_key = (-999, -999, -999);
    }

    pub fn dpi_scale(&self) -> f64 {
        // SAFETY: GetDpiForWindow is called with self.hwnd which is a valid window handle.
        unsafe {
            let dpi = GetDpiForWindow(self.hwnd);
            if dpi >= 96 { f64::from(dpi) / 96.0 } else { 1.0 }
        }
    }

    pub fn cursor_in_client(&self) -> bool {
        // SAFETY: pt and tl are stack POINT/RECT buffers passed by pointer to
        // GetCursorPos/ScreenToClient/ClientToScreen.
        unsafe {
            let mut pt = std::mem::zeroed::<POINT>();
            if GetCursorPos(&mut pt) == 0 {
                return false;
            }
            let mut rect = std::mem::zeroed::<RECT>();
            if GetClientRect(self.hwnd, &mut rect) == 0 {
                return false;
            }
            let mut tl = POINT { x: 0, y: 0 };
            let _ = ClientToScreen(self.hwnd, &mut tl);
            pt.x >= tl.x
                && pt.x < tl.x + (rect.right - rect.left)
                && pt.y >= tl.y
                && pt.y < tl.y + (rect.bottom - rect.top)
        }
    }

    pub fn update_cursor(
        &mut self,
        visible: bool,
        kind: i64,
        custom: Option<&(u32, u32, Vec<u8>, u32, u32)>,
        click_state: bool,
    ) {
        // SAFETY: ShowCursor only adjusts thread display counter and cursor handles come from valid builtin or custom
        // cursor fields.
        unsafe {
            let in_client = self.cursor_in_client() && self.app_active;
            match cursor_choice(
                visible,
                in_client,
                custom,
                kind,
                click_state,
                !self.cursor_click.is_null(),
                !self.cursor_normal.is_null(),
            ) {
                CursorChoice::Hidden => {
                    if self.cursor_visible {
                        ShowCursor(0);
                        self.cursor_visible = false;
                    }
                    self.cursor_cache_key = (-999, 0, 0);
                    false
                }
                CursorChoice::SystemArrow => {
                    if !self.cursor_visible {
                        ShowCursor(1);
                        self.cursor_visible = true;
                    }
                    self.set_hcursor_slot(arrow_handle(), 0, 0, -1);
                    false
                }
                CursorChoice::BuiltinClick => {
                    if !self.cursor_visible {
                        ShowCursor(1);
                        self.cursor_visible = true;
                    }
                    self.set_hcursor_slot(self.cursor_click, -1001, 1, 0);
                    false
                }
                CursorChoice::BuiltinNormal => {
                    if !self.cursor_visible {
                        ShowCursor(1);
                        self.cursor_visible = true;
                    }
                    self.set_hcursor_slot(self.cursor_normal, -1001, 0, 0);
                    false
                }
                CursorChoice::CustomImage => self.apply_custom_cursor(custom),
                CursorChoice::SystemKind(k) => {
                    if !self.cursor_visible {
                        ShowCursor(1);
                        self.cursor_visible = true;
                    }
                    let id = match k {
                        1 => IDC_IBEAM,
                        2 => IDC_WAIT,
                        3 => IDC_CROSS,
                        4 => IDC_UPARROW,
                        5 => IDC_SIZENWSE,
                        6 => IDC_SIZENESW,
                        7 => IDC_SIZEWE,
                        8 => IDC_SIZENS,
                        9 => IDC_SIZEALL,
                        10 => IDC_NO,
                        11 => IDC_HAND,
                        12 => IDC_APPSTARTING,
                        13 => IDC_HELP,
                        _ => IDC_ARROW,
                    };
                    self.set_system_cursor(id, k);
                    false
                }
            };
        }
    }

    fn apply_custom_cursor(&mut self, custom: Option<&(u32, u32, Vec<u8>, u32, u32)>) -> bool {
        if !self.cursor_visible {
            // SAFETY: ShowCursor increments the thread cursor display count and uses no pointers.
            unsafe {
                ShowCursor(1);
            }
            self.cursor_visible = true;
        }
        if let Some((w, h, rgba, hx, hy)) = custom {
            let hash = hash_rgba(rgba);
            // SAFETY: self.custom_cursor is only destroyed when non-null and replaced atomically with a freshly created
            // HCURSOR.
            unsafe {
                if self.custom_cursor.is_null()
                    || self.custom_cursor_dims != (*w, *h, *hx, *hy)
                    || self.custom_cursor_rgba_hash != hash
                {
                    let hcur = cursor_from_rgba(*w, *h, rgba, *hx, *hy);
                    if !hcur.is_null() {
                        if !self.custom_cursor.is_null() {
                            DestroyCursor(self.custom_cursor);
                        }
                        self.custom_cursor = hcur;
                        self.custom_cursor_dims = (*w, *h, *hx, *hy);
                        self.custom_cursor_rgba_hash = hash;
                    }
                }
                if !self.custom_cursor.is_null() {
                    let hcur = self.custom_cursor.cast::<c_void>();
                    set_current_cursor_handle(hcur as isize);
                    SetCursor(hcur);
                    self.cursor_cache_key = (-1000, hcur as isize, 0);
                    self.system_cursor_kind = -1000;
                    return true;
                }
            }
        }
        false
    }

    fn set_hcursor_slot(&mut self, hcur: HCURSOR, tag: i64, sub: i64, sub2: i64) {
        if hcur.is_null() {
            return;
        }
        let hcur_ptr = hcur.cast::<c_void>();
        if self.cursor_cache_key != (tag, hcur_ptr as isize, sub ^ sub2) {
            // SAFETY: SetCursor receives a non-null HCURSOR obtained from a loaded system or custom cursor handle.
            unsafe {
                set_current_cursor_handle(hcur_ptr as isize);
                SetCursor(hcur_ptr);
            }
            self.cursor_cache_key = (tag, hcur_ptr as isize, sub ^ sub2);
        }
        self.system_cursor_kind = tag;
    }

    fn set_system_cursor(&mut self, id: windows_sys::core::PCWSTR, kind: i64) {
        // SAFETY: LoadCursorW with null instance and a predefined system cursor identifier returns a shared cursor
        // handle.
        unsafe {
            let hcur = LoadCursorW(std::ptr::null_mut(), id);
            if !hcur.is_null() {
                self.set_hcursor_slot(hcur, kind, 2, kind);
            }
        }
    }

    pub fn force_cursor_visible(&mut self) {
        if !self.cursor_visible {
            // SAFETY: ShowCursor only increments the thread cursor display counter and uses no pointers.
            unsafe {
                ShowCursor(1);
            }
            self.cursor_visible = true;
        }
    }
    pub fn present_dialog_with_tunnel(
        &self,
        request: &DialogRequest,
        tunnel: Option<&yu_format::text::TunnelTable>,
    ) -> DialogAnswer {
        let texts = yu_host::dialog::decode_dialog_texts(
            request.codec,
            tunnel,
            &request.caption,
            &request.text,
            &request.default_input,
        );
        let caption = texts.caption;
        let text = texts.text;
        if !request.input {
            let flags = match request.buttons {
                DialogButtons::Ok => MB_OK,
                DialogButtons::OkCancel => MB_OKCANCEL,
                DialogButtons::YesNo => MB_YESNO,
                DialogButtons::YesNoCancel => MB_YESNOCANCEL,
            } | match request.icon {
                DialogIcon::Error => MB_ICONERROR,
                DialogIcon::Warning => MB_ICONWARNING,
                DialogIcon::Question => MB_ICONQUESTION,
                _ => MB_ICONINFORMATION,
            };
            let hidden = self.is_minimized();
            let parent = if hidden { std::ptr::null_mut() } else { self.hwnd };
            let extra = if hidden {
                MB_TOPMOST | MB_SETFOREGROUND
            } else {
                MB_APPLMODAL
            };
            // SAFETY: wide() temporary NUL-terminated buffers outlive the synchronous MessageBoxW call and parent is
            // either null or self.hwnd.
            let res = unsafe { MessageBoxW(parent, wide(&text).as_ptr(), wide(&caption).as_ptr(), flags | extra) };
            let button = match res {
                IDOK | IDYES => 1,
                IDCANCEL if request.buttons != DialogButtons::Ok => request.buttons.count(),
                IDNO => 2,
                _ => request.default_button.max(1).min(request.buttons.count()),
            };
            // SAFETY: self.hwnd is checked with IsWindow before EnableWindow/SetForegroundWindow/SetFocus are called on
            // it.
            unsafe {
                if !hidden && IsWindow(self.hwnd) != 0 && IsWindowVisible(self.hwnd) != 0 {
                    EnableWindow(self.hwnd, 1);
                    let _ = SetForegroundWindow(self.hwnd);
                    SetFocus(self.hwnd);
                }
            }
            return DialogAnswer { button, text: None };
        }

        let default_text = texts.default_input;
        // SAFETY: `self.hwnd` is a live top-level window handle owned by this `WinWindow`.
        let (button, text) =
            unsafe { run_input_dialog(self.hwnd, &caption, &text, &default_text, request.input_limit) };
        DialogAnswer { button, text }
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
