use std::cell::RefCell;
use std::ffi::c_void;
use std::num::NonZeroIsize;

use raw_window_handle::RawDisplayHandle;
use raw_window_handle::RawWindowHandle;
use raw_window_handle::Win32WindowHandle;
use raw_window_handle::WindowsDisplayHandle;
use windows_sys::Win32::Foundation::*;
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::SS_LEFT;
use windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::{
    EnableWindow, ReleaseCapture, SetCapture, SetFocus, TME_LEAVE, TRACKMOUSEEVENT, TrackMouseEvent,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

use yu_vm::dialog::{DialogButtons, DialogIcon, DialogRequest};

use crate::tray::TRAY_CALLBACK_MSG;
use crate::tray::TRAY_POPUP_RETURN_MSG;
use crate::tray::WinTray;

pub use crate::tray::TrayEventKind;

#[derive(Clone, Copy, Debug)]
pub struct ClientPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug)]
pub enum RawInputEvent {
    Quit,
    Key { vk: u16, down: bool, repeat: bool },
    MouseMoved { point: ClientPoint },
    MouseButton { button: &'static str, down: bool, point: ClientPoint },
    Wheel { delta: i32 },
    FocusLost,
    HostMinimizeButton,
    HostMaximizeToggle,
    HostRestoreButton,
    WindowMinimizedState(bool),
    WindowActiveState(bool),
    HostMenuCommand(i64),
    Tray(TrayEventKind),
    ClosePopupMenu,
}

pub struct DialogAnswer {
    pub button: u8,
    pub text: Option<String>,
}

pub const IDM_RESET_WINDOW_SIZE: u32 = 0x7531;

thread_local! {
    static EVENTS: RefCell<Vec<RawInputEvent>> = const { RefCell::new(Vec::new()) };
    static CUR_HCURSOR: RefCell<isize> = const { RefCell::new(0) };
    static LOGICAL_ASPECT: RefCell<(i32, i32)> = const { RefCell::new((1024, 768)) };
    static TRACKING_LEAVE: RefCell<bool> = const { RefCell::new(false) };
}

fn push_event(ev: RawInputEvent) {
    EVENTS.with(|q| q.borrow_mut().push(ev));
}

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
    pub tray: WinTray,
}

impl WinWindow {
    pub fn create(title: &str, game_w: u32, game_h: u32) -> Self {
        unsafe {
            let _ = SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
            let hinstance = GetModuleHandleW(std::ptr::null());
            let class_name = wide("EuphoriaWinWindowClass");
            let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
            CUR_HCURSOR.with(|c| *c.borrow_mut() = arrow as isize);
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
            let target_client_w = (game_w * 5 / 4).max(1024).max(1) as i32;
            let target_client_h = (game_h * 5 / 4).max(768).max(1) as i32;
            let mut rect = RECT { left: 0, top: 0, right: target_client_w, bottom: target_client_h };
            let _ = AdjustWindowRectEx(&mut rect, style, 0, exstyle);
            let outer_w = rect.right - rect.left;
            let outer_h = rect.bottom - rect.top;

            let monitor = MonitorFromPoint(POINT { x: 0, y: 0 }, MONITOR_DEFAULTTOPRIMARY);
            let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
            let _ = GetMonitorInfoW(monitor, &mut mi);
            let work_w = mi.rcWork.right - mi.rcWork.left;
            let work_h = mi.rcWork.bottom - mi.rcWork.top;
            let (final_w, final_h) = if outer_w > work_w - 40 || outer_h > work_h - 60 {
                let scale = ((work_w - 80) as f64 / f64::from(outer_w)).min((work_h - 100) as f64 / f64::from(outer_h));
                ((f64::from(outer_w) * scale) as i32, (f64::from(outer_h) * scale) as i32)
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
            let sys_menu = GetSystemMenu(hwnd, 0);
            if !sys_menu.is_null() {
                AppendMenuW(sys_menu, MF_SEPARATOR, 0, std::ptr::null());
                AppendMenuW(sys_menu, MF_STRING, IDM_RESET_WINDOW_SIZE as usize, wide("初始化窗口大小").as_ptr());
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
                tray: WinTray::new(hwnd),
            }
        }
    }

    pub fn set_app_icon_rgba(&mut self, rgba: &[u8], width: u32, height: u32) {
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
        unsafe {
            let _ = ShowWindow(self.hwnd, SW_SHOW);
            let _ = UpdateWindow(self.hwnd);
            self.focus_window();
        }
    }

    pub fn hwnd_raw(&self) -> HWND {
        self.hwnd
    }

    pub fn hwnd_c_void(&self) -> *mut c_void {
        self.hwnd as *mut c_void
    }

    pub fn surface_handles(&self) -> (RawDisplayHandle, RawWindowHandle) {
        let hwnd = NonZeroIsize::new(self.hwnd as isize).expect("hwnd non-zero");
        (
            RawDisplayHandle::Windows(WindowsDisplayHandle::new()),
            RawWindowHandle::Win32(Win32WindowHandle::new(hwnd)),
        )
    }

    pub fn client_size(&self) -> (u32, u32) {
        unsafe {
            let mut rect = std::mem::zeroed::<RECT>();
            if GetClientRect(self.hwnd, &mut rect) != 0 {
                return ((rect.right - rect.left).max(1) as u32, (rect.bottom - rect.top).max(1) as u32);
            }
        }
        (1024, 768)
    }

    pub fn outer_size(&self) -> (u32, u32) {
        unsafe {
            let mut rect = std::mem::zeroed::<RECT>();
            if GetWindowRect(self.hwnd, &mut rect) != 0 {
                return ((rect.right - rect.left).max(1) as u32, (rect.bottom - rect.top).max(1) as u32);
            }
        }
        self.client_size()
    }

    pub fn outer_pos(&self) -> (i64, i64) {
        unsafe {
            let mut rect = std::mem::zeroed::<RECT>();
            if GetWindowRect(self.hwnd, &mut rect) != 0 {
                return (i64::from(rect.left), i64::from(rect.top));
            }
        }
        (0, 0)
    }

    pub fn window_title(&self) -> String {
        unsafe {
            let mut buf = [0u16; 512];
            let n = GetWindowTextW(self.hwnd, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
            String::from_utf16_lossy(&buf[..n])
        }
    }

    pub fn is_minimized(&self) -> bool {
        unsafe { IsIconic(self.hwnd) != 0 || self.tray_hidden || IsWindowVisible(self.hwnd) == 0 }
    }

    pub fn is_maximized(&self) -> bool {
        unsafe { IsZoomed(self.hwnd) != 0 }
    }

    pub fn is_foreground(&self) -> bool {
        unsafe { GetForegroundWindow() == self.hwnd }
    }

    pub fn fullscreen_flag(&self) -> bool {
        self.fullscreen
    }

    pub fn is_hidden_or_inactive(&self) -> bool {
        self.is_minimized()
    }

    pub fn reset_to_default_size(&mut self) {
        if self.fullscreen {
            self.set_fullscreen(false);
        }
        self.set_client_size(1024, 768);
    }

    pub fn set_outer_size(&mut self, width: u32, height: u32) {
        if self.fullscreen || width == 0 || height == 0 {
            return;
        }
        unsafe {
            let mut rect = std::mem::zeroed::<RECT>();
            GetWindowRect(self.hwnd, &mut rect);
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOP,
                rect.left,
                rect.top,
                width as i32,
                height as i32,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }

    pub fn set_logical_size(&self, w: u32, h: u32) {
        if w > 0 && h > 0 {
            LOGICAL_ASPECT.with(|a| *a.borrow_mut() = (w as i32, h as i32));
        }
    }

    pub fn set_client_size(&mut self, width: u32, height: u32) {
        if self.fullscreen || width == 0 || height == 0 {
            return;
        }
        unsafe {
            let mut rect = RECT { left: 0, top: 0, right: width as i32, bottom: height as i32 };
            let style = GetWindowLongW(self.hwnd, GWL_STYLE) as u32;
            let exstyle = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
            let _ = AdjustWindowRectEx(&mut rect, style, 0, exstyle);
            let mut cur = std::mem::zeroed::<RECT>();
            GetWindowRect(self.hwnd, &mut cur);
            let w = rect.right - rect.left;
            let h = rect.bottom - rect.top;
            let _ = SetWindowPos(
                self.hwnd,
                HWND_TOP,
                cur.left,
                cur.top,
                w,
                h,
                SWP_NOACTIVATE | SWP_NOZORDER,
            );
        }
    }

    pub fn move_to(&mut self, x: i64, y: i64) {
        if self.fullscreen {
            return;
        }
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
        unsafe {
            let fg = GetForegroundWindow();
            let cur_tid = windows_sys::Win32::System::Threading::GetCurrentThreadId();
            let fg_tid = windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId(fg, std::ptr::null_mut());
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
        unsafe {
            let mut info = FLASHWINFO {
                cbSize: std::mem::size_of::<FLASHWINFO>() as u32,
                hwnd: self.hwnd,
                dwFlags: if count == 0 { FLASHW_STOP } else { FLASHW_ALL | FLASHW_TIMERNOFG },
                uCount: count.unsigned_abs().min(u32::MAX as u64) as u32,
                dwTimeout: timeout_ms.clamp(0, 60_000) as u32,
            };
            let _ = FlashWindowEx(&mut info);
        }
    }

    pub fn warp_cursor_client(&self, x: i32, y: i32) {
        unsafe {
            let mut pt = POINT { x, y };
            if ClientToScreen(self.hwnd, &mut pt) != 0 {
                SetCursorPos(pt.x, pt.y);
            }
        }
    }

    pub fn set_title(&self, title: &str) {
        unsafe {
            let _ = SetWindowTextW(self.hwnd, wide(title).as_ptr());
        }
    }

    pub fn set_fullscreen(&mut self, on: bool) {
        if self.fullscreen == on {
            return;
        }
        unsafe {
            if on {
                if !self.is_maximized() {
                    self.windowed_style = GetWindowLongW(self.hwnd, GWL_STYLE) as u32;
                    self.windowed_exstyle = GetWindowLongW(self.hwnd, GWL_EXSTYLE) as u32;
                    let _ = GetWindowRect(self.hwnd, &mut self.windowed_rect);
                }
                let monitor = MonitorFromWindow(self.hwnd, MONITOR_DEFAULTTONEAREST);
                let mut mi = MONITORINFO { cbSize: std::mem::size_of::<MONITORINFO>() as u32, ..std::mem::zeroed() };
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
        unsafe {
            match mode {
                0 => {
                    self.tray_hidden = false;
                    let _ = OpenIcon(self.hwnd);
                    let _ = ShowWindow(self.hwnd, SW_SHOW);
                    let _ = ShowWindow(self.hwnd, SW_RESTORE);
                    let _ = SetForegroundWindow(self.hwnd);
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

    pub fn minimize_to_tray_window(&mut self) {
        self.apply_minimize_mode(1);
    }

    pub fn restore_from_tray_window(&mut self) {
        self.apply_minimize_mode(0);
    }

    pub fn apply_toggle_maximize(&mut self) {
        if self.is_maximized() {
            self.set_maximized(false);
        } else {
            self.set_maximized(true);
        }
    }

    pub fn poll_events(&mut self) -> Vec<RawInputEvent> {
        unsafe {
            let mut msg: MSG = std::mem::zeroed();
            while PeekMessageW(&mut msg, std::ptr::null_mut(), 0, 0, PM_REMOVE) != 0 {
                if msg.message == WM_QUIT {
                    push_event(RawInputEvent::Quit);
                    continue;
                }
                if msg.message == TRAY_CALLBACK_MSG {
                    if let Some(ev) = self.tray.handle_callback(msg.lParam as usize) {
                        push_event(RawInputEvent::Tray(match ev {
                            crate::tray::TrayEventKind::LeftDown => TrayEventKind::LeftDown,
                            crate::tray::TrayEventKind::LeftUp => TrayEventKind::LeftUp,
                            crate::tray::TrayEventKind::DoubleClick => TrayEventKind::DoubleClick,
                            crate::tray::TrayEventKind::ContextMenu => TrayEventKind::ContextMenu,
                        }));
                    }
                    continue;
                }
                if msg.message == TRAY_POPUP_RETURN_MSG {
                    push_event(RawInputEvent::ClosePopupMenu);
                    continue;
                }
                let _ = TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        EVENTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
    }

    pub fn pump_once(&mut self) {
        let _ = self.poll_events();
    }

    pub fn install_builtin_cursors(
        &mut self,
        normal: Option<(u32, u32, Vec<u8>)>,
        click: Option<(u32, u32, Vec<u8>)>,
    ) {
        if let Some((w, h, rgba)) = normal {
            let hc = scaled_cursor(&rgba, w, h, 32, 11, 6);
            if !hc.is_null() {
                self.cursor_normal = hc;
            }
        }
        if let Some((w, h, rgba)) = click {
            let hc = scaled_cursor(&rgba, w, h, 32, 24, 12);
            if !hc.is_null() {
                self.cursor_click = hc;
            }
        }
    }

    pub fn cursor_in_client(&self) -> bool {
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
            pt.x >= tl.x && pt.x < tl.x + (rect.right - rect.left) && pt.y >= tl.y && pt.y < tl.y + (rect.bottom - rect.top)
        }
    }

    pub fn update_cursor(
        &mut self,
        visible: bool,
        kind: i64,
        custom: Option<&(u32, u32, Vec<u8>, u32, u32)>,
        click_state: bool,
    ) {
        unsafe {
            let in_client = self.cursor_in_client();
            let eff_visible = visible || !in_client;
            if eff_visible != self.cursor_visible {
                ShowCursor(if eff_visible { 1 } else { 0 });
                self.cursor_visible = eff_visible;
            }
            if !eff_visible {
                return;
            }
            if !in_client {
                let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
                if !arrow.is_null() {
                    CUR_HCURSOR.with(|c| *c.borrow_mut() = arrow as isize);
                    SetCursor(arrow);
                    self.system_cursor_kind = 0;
                }
                return;
            }
            if custom.is_none() {
                let builtin = if click_state && !self.cursor_click.is_null() {
                    self.cursor_click
                } else if !self.cursor_normal.is_null() {
                    self.cursor_normal
                } else {
                    std::ptr::null_mut()
                };
                if !builtin.is_null() {
                    CUR_HCURSOR.with(|c| *c.borrow_mut() = builtin as isize);
                    if self.system_cursor_kind != -1001 {
                        SetCursor(builtin);
                    }
                    self.system_cursor_kind = -1001;
                    return;
                }
            }
            if let Some((w, h, rgba, hx, hy)) = custom {
                if self.custom_cursor.is_null() || self.system_cursor_kind != -1000 || kind != -1000 {
                    let hcur = cursor_from_rgba(*w, *h, rgba, *hx, *hy);
                    if !hcur.is_null() {
                        if !self.custom_cursor.is_null() {
                            DestroyCursor(self.custom_cursor);
                        }
                        self.custom_cursor = hcur;
                    }
                }
                if !self.custom_cursor.is_null() {
                    CUR_HCURSOR.with(|c| *c.borrow_mut() = self.custom_cursor as isize);
                    SetCursor(self.custom_cursor);
                    self.system_cursor_kind = -1000;
                    return;
                }
            }
            if self.system_cursor_kind != kind || self.system_cursor_kind == -1000 {
                let id = match kind {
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
                let hcur = LoadCursorW(std::ptr::null_mut(), id);
                if !hcur.is_null() {
                    CUR_HCURSOR.with(|c| *c.borrow_mut() = hcur as isize);
                    SetCursor(hcur);
                }
            }
            self.system_cursor_kind = kind;
        }
    }

    pub fn force_cursor_visible(&mut self) {
        if !self.cursor_visible {
            unsafe {
                ShowCursor(1);
            }
            self.cursor_visible = true;
        }
    }

    pub fn present_alert(&self, title: &str, message: &str) {
        unsafe {
            let _ = MessageBoxW(
                self.hwnd,
                wide(message).as_ptr(),
                wide(title).as_ptr(),
                MB_OK | MB_ICONWARNING | MB_APPLMODAL,
            );
        }
    }

    pub fn present_dialog(&self, request: &DialogRequest) -> DialogAnswer {
        self.present_dialog_with_tunnel(request, None)
    }

    pub fn present_dialog_with_tunnel(
        &self,
        request: &DialogRequest,
        tunnel: Option<&yu_format::text::TunnelTable>,
    ) -> DialogAnswer {
        let decode = |bytes: &[u8], origin: &[u8]| -> String {
            if let Some(t) = tunnel {
                let (chars, _) = yu_format::text::TextCodec::with_tunnel(yu_format::Codec::Cp932, t).decode_lossy(bytes);
                return chars.into_iter().collect();
            }
            request.codec.decode(bytes, origin).unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
        };
        let caption = decode(&request.caption, b"dialog-caption");
        let text = decode(&request.text, b"dialog-text");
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
            let extra = if hidden { MB_TOPMOST | MB_SETFOREGROUND } else { MB_APPLMODAL };
            let res = unsafe { MessageBoxW(parent, wide(&text).as_ptr(), wide(&caption).as_ptr(), flags | extra) };
            let button = match res {
                IDOK | IDYES => 1,
                IDCANCEL if request.buttons != DialogButtons::Ok => request.buttons.count(),
                IDNO => 2,
                _ => request.default_button.max(1).min(request.buttons.count()),
            };
            return DialogAnswer { button, text: None };
        }

        let default_text = decode(&request.default_input, b"dialog-input");
        let (button, text) = run_input_dialog(self.hwnd, &caption, &text, &default_text, request.input_limit);
        DialogAnswer { button, text }
    }
}

impl Drop for WinWindow {
    fn drop(&mut self) {
        self.tray.remove_icon();
        self.force_cursor_visible();
        if !self.custom_cursor.is_null() {
            unsafe {
                DestroyCursor(self.custom_cursor);
            }
        }
        unsafe {
            if !self.cursor_normal.is_null() { DestroyCursor(self.cursor_normal); }
            if !self.cursor_click.is_null() { DestroyCursor(self.cursor_click); }
            for icon in self.app_icons.drain(..) {
                if !icon.is_null() {
                    DestroyIcon(icon);
                }
            }
        }
        unsafe {
            let _ = DestroyWindow(self.hwnd);
        }
    }
}

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            push_event(RawInputEvent::Quit);
            return 0;
        }
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            unsafe {
                let mut ps = std::mem::zeroed::<PAINTSTRUCT>();
                BeginPaint(hwnd, &mut ps);
                EndPaint(hwnd, &ps);
            }
            return 0;
        }
        WM_COMMAND => {
            let id = (wparam as u32) & 0xFFFF;
            if id != 0 {
                if id == IDM_RESET_WINDOW_SIZE {
                    push_event(RawInputEvent::HostMenuCommand(0x7531));
                } else {
                    push_event(RawInputEvent::HostMenuCommand(i64::from(id)));
                }
            }
            return 0;
        }
        WM_SYSCOMMAND => {
            let cmd = (wparam as u32) & 0xFFF0;
            match cmd {
                SC_MINIMIZE => {
                    push_event(RawInputEvent::HostMinimizeButton);
                    return 0;
                }
                SC_CLOSE => {
                    push_event(RawInputEvent::Quit);
                    return 0;
                }
                SC_MAXIMIZE => {
                    push_event(RawInputEvent::HostMaximizeToggle);
                    return 0;
                }
                SC_RESTORE => {
                    push_event(RawInputEvent::HostRestoreButton);
                    return 0;
                }
                _ => {}
            }
        }
        WM_SIZING => {
            let edge = wparam as u32;
            let rect = lparam as *mut RECT;
            if !rect.is_null() {
                unsafe {
                    adjust_sizing_rect(hwnd, edge, &mut *rect);
                }
                return 1;
            }
        }
        WM_GETMINMAXINFO => {
            let mmi = lparam as *mut MINMAXINFO;
            if !mmi.is_null() {
                unsafe {
                    let (lw, lh) = LOGICAL_ASPECT.with(|a| *a.borrow());
                    if lw > 0 && lh > 0 {
                        let ratio = lw as f64 / lh as f64;
                        let min_cw = 640i32.max((480.0 * ratio).round() as i32);
                        let min_ch = (min_cw as f64 / ratio).round() as i32;
                        let mut rect = std::mem::zeroed::<RECT>();
                        GetClientRect(hwnd, &mut rect);
                        let mut tl = POINT { x: 0, y: 0 };
                        let mut br = POINT { x: rect.right, y: rect.bottom };
                        let _ = ClientToScreen(hwnd, &mut tl);
                        let _ = ClientToScreen(hwnd, &mut br);
                        let frame_w = (br.x - tl.x) - (rect.right - rect.left);
                        let frame_h = (br.y - tl.y) - (rect.bottom - rect.top);
                        (*mmi).ptMinTrackSize = POINT {
                            x: min_cw + frame_w,
                            y: min_ch + frame_h,
                        };
                    }
                }
            }
        }
        0x02A3 => {
            TRACKING_LEAVE.with(|t| *t.borrow_mut() = false);
            unsafe {
                let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
                CUR_HCURSOR.with(|c| *c.borrow_mut() = arrow as isize);
                SetCursor(arrow);
            }
            return 0;
        }
        WM_SIZE => {
            let kind = wparam as u32;
            if kind == SIZE_MINIMIZED {
                push_event(RawInputEvent::WindowMinimizedState(true));
            } else if kind == SIZE_RESTORED || kind == SIZE_MAXIMIZED {
                push_event(RawInputEvent::WindowMinimizedState(false));
            }
        }
        WM_ACTIVATE => {
            let active = (wparam as u32 & 0xFFFF) != WA_INACTIVE as u32;
            push_event(RawInputEvent::WindowActiveState(active));
            if !active {
                push_event(RawInputEvent::FocusLost);
            }
        }
        WM_KILLFOCUS => {
            push_event(RawInputEvent::FocusLost);
            return 0;
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            let vk = wparam as u16;
            let repeat = (lparam & 0x4000_0000) != 0;
            push_event(RawInputEvent::Key { vk, down: true, repeat });
            return 0;
        }
        WM_KEYUP | WM_SYSKEYUP => {
            let vk = wparam as u16;
            push_event(RawInputEvent::Key { vk, down: false, repeat: false });
            return 0;
        }
        WM_CHAR => return 0,
        WM_MOUSEMOVE => {
            if !TRACKING_LEAVE.with(|t| *t.borrow()) {
                unsafe {
                    let mut tme = TRACKMOUSEEVENT {
                        cbSize: std::mem::size_of::<TRACKMOUSEEVENT>() as u32,
                        dwFlags: TME_LEAVE,
                        hwndTrack: hwnd,
                        dwHoverTime: 0,
                    };
                    if TrackMouseEvent(&mut tme) != 0 {
                        TRACKING_LEAVE.with(|t| *t.borrow_mut() = true);
                    }
                }
            }
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            push_event(RawInputEvent::MouseMoved { point: ClientPoint { x: f64::from(x), y: f64::from(y) } });
            return 0;
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_MBUTTONDOWN | WM_MBUTTONUP => {
            let x = (lparam & 0xFFFF) as i16 as i32;
            let y = ((lparam >> 16) & 0xFFFF) as i16 as i32;
            let (button, down) = match msg {
                WM_LBUTTONDOWN => ("MOUSE_L", true),
                WM_LBUTTONUP => ("MOUSE_L", false),
                WM_RBUTTONDOWN => ("MOUSE_R", true),
                WM_RBUTTONUP => ("MOUSE_R", false),
                WM_MBUTTONDOWN => ("MOUSE_M", true),
                _ => ("MOUSE_M", false),
            };
            unsafe {
                if down { SetCapture(hwnd); } else { ReleaseCapture(); }
            }
            push_event(RawInputEvent::MouseButton {
                button,
                down,
                point: ClientPoint { x: f64::from(x), y: f64::from(y) },
            });
            return 0;
        }
        WM_XBUTTONDOWN | WM_XBUTTONUP => {
            let hi = ((wparam >> 16) & 0xFFFF) as u16;
            let vk = if hi == 2 { 0x06 } else { 0x05 };
            push_event(RawInputEvent::Key { vk, down: msg == WM_XBUTTONDOWN, repeat: false });
            return 1;
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xFFFF) as i16 as i32;
            push_event(RawInputEvent::Wheel { delta });
            return 0;
        }
        WM_SETCURSOR => {
            if ((lparam >> 16) & 0xFFFF) as u32 == HTCLIENT as u32 {
                unsafe {
                    let cur = CUR_HCURSOR.with(|c| *c.borrow()) as HCURSOR;
                    SetCursor(cur);
                }
                return 1;
            }
        }

        _ => {}
    }
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn run_input_dialog(parent: HWND, caption: &str, prompt: &str, initial: &str, limit: u32) -> (u8, Option<String>) {
    const EDIT_ID: i32 = 1001;
    const BTN_OK: i32 = 1002;
    const BTN_CANCEL: i32 = 1003;

    thread_local! {
        static FINISHED: RefCell<Option<(u8, Option<String>)>> = const { RefCell::new(None) };
    }

    unsafe extern "system" fn dlg_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        unsafe {
            match msg {
                WM_COMMAND => {
                    let id = (wparam & 0xFFFF) as i32;
                    if id == BTN_OK {
                        let edit = GetDlgItem(hwnd, EDIT_ID);
                        let mut buf = vec![0u16; 1024];
                        let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
                        FINISHED.with(|f| *f.borrow_mut() = Some((1, Some(String::from_utf16_lossy(&buf[..n])))));
                        let _ = DestroyWindow(hwnd);
                        return 1;
                    } else if id == BTN_CANCEL || id == IDCANCEL as i32 {
                        FINISHED.with(|f| *f.borrow_mut() = Some((2, None)));
                        let _ = DestroyWindow(hwnd);
                        return 1;
                    }
                }
                WM_CLOSE => {
                    FINISHED.with(|f| *f.borrow_mut() = Some((2, None)));
                    let _ = DestroyWindow(hwnd);
                    return 1;
                }
                _ => {}
            }
        }
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    unsafe {
        FINISHED.with(|f| *f.borrow_mut() = None);
        let hinstance = GetModuleHandleW(std::ptr::null());
        let class_name = wide("EuphoriaInputDialog");
        let wc = WNDCLASSW {
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(dlg_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinstance,
            hIcon: LoadIconW(std::ptr::null_mut(), IDI_APPLICATION),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: GetSysColorBrush(COLOR_3DFACE),
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
        };
        let _ = RegisterClassW(&wc);

        let style = WS_POPUP | WS_CAPTION | WS_SYSMENU;
        let hwnd = CreateWindowExW(
            WS_EX_DLGMODALFRAME,
            class_name.as_ptr(),
            wide(caption).as_ptr(),
            style,
            0,
            0,
            420,
            215,
            parent,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        if hwnd.is_null() {
            let _ = MessageBoxW(parent, wide(&format!("{prompt}\n{initial}")).as_ptr(), wide(caption).as_ptr(), MB_OK);
            return (1, Some(initial.to_string()));
        }
        EnableWindow(parent, 0);

        CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide(prompt).as_ptr(),
            WS_CHILD | WS_VISIBLE | SS_LEFT as u32,
            20,
            20,
            370,
            50,
            hwnd,
            std::ptr::null_mut(),
            hinstance,
            std::ptr::null(),
        );
        let edit = CreateWindowExW(
            WS_EX_CLIENTEDGE,
            wide("EDIT").as_ptr(),
            wide(initial).as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | ES_AUTOHSCROLL as u32,
            20,
            80,
            370,
            28,
            hwnd,
            EDIT_ID as isize as HMENU,
            hinstance,
            std::ptr::null(),
        );
        if limit > 0 && limit < 65535 {
            SendMessageW(edit, EM_SETLIMITTEXT, limit as WPARAM, 0);
        }
        CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide("OK").as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_DEFPUSHBUTTON as u32,
            200,
            130,
            90,
            30,
            hwnd,
            BTN_OK as isize as HMENU,
            hinstance,
            std::ptr::null(),
        );
        CreateWindowExW(
            0,
            wide("BUTTON").as_ptr(),
            wide("Cancel").as_ptr(),
            WS_CHILD | WS_VISIBLE | WS_TABSTOP | BS_PUSHBUTTON as u32,
            300,
            130,
            90,
            30,
            hwnd,
            BTN_CANCEL as isize as HMENU,
            hinstance,
            std::ptr::null(),
        );

        let mut r = std::mem::zeroed::<RECT>();
        let _ = GetWindowRect(parent, &mut r);
        let x = r.left + ((r.right - r.left - 420).max(0) / 2);
        let y = r.top + ((r.bottom - r.top - 215).max(0) / 2);
        SetWindowPos(hwnd, HWND_TOP, x, y, 0, 0, SWP_NOSIZE);
        let _ = ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);
        SetForegroundWindow(hwnd);
        SetFocus(edit);

        let mut msg: MSG = std::mem::zeroed();
        loop {
            let finished = FINISHED.with(|f| f.borrow().is_some());
            if finished || IsWindow(hwnd) == 0 {
                break;
            }
            let ret = GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0);
            if ret <= 0 {
                break;
            }
            if IsDialogMessageW(hwnd, &msg) == 0 {
                TranslateMessage(&msg);
                DispatchMessageW(&msg);
            }
        }
        if IsWindow(hwnd) != 0 {
            let _ = DestroyWindow(hwnd);
        }
        EnableWindow(parent, 1);
        SetForegroundWindow(parent);
        SetFocus(parent);
        FINISHED.with(|f| f.borrow_mut().take().unwrap_or((2, None)))
    }
}

fn client_border_size(hwnd: HWND) -> (i32, i32) {
    unsafe {
        let mut rc = std::mem::zeroed::<RECT>();
        GetClientRect(hwnd, &mut rc);
        let mut tl = POINT { x: 0, y: 0 };
        let mut br = POINT { x: rc.right, y: rc.bottom };
        let _ = ClientToScreen(hwnd, &mut tl);
        let _ = ClientToScreen(hwnd, &mut br);
        let bw = (br.x - tl.x) - (rc.right - rc.left);
        let bh = (br.y - tl.y) - (rc.bottom - rc.top);
        (bw.max(0), bh.max(0))
    }
}

fn adjust_sizing_rect(hwnd: HWND, edge: u32, r: &mut RECT) {
    if unsafe { IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 } {
        return;
    }
    let (lw, lh) = LOGICAL_ASPECT.with(|a| *a.borrow());
    if lw <= 0 || lh <= 0 {
        return;
    }
    let ratio = lw as f64 / lh as f64;
    let (fw, fh) = client_border_size(hwnd);
    let cw = (r.right - r.left - fw).max(1);
    let ch = (r.bottom - r.top - fh).max(1);

    let (mut ncw, mut nch) = match edge {
        WMSZ_LEFT | WMSZ_RIGHT => (cw, ((cw as f64) / ratio).round() as i32),
        WMSZ_TOP | WMSZ_BOTTOM => (((ch as f64) * ratio).round() as i32, ch),
        _ => {
            if cw as f64 / ch as f64 >= ratio {
                (((ch as f64) * ratio).round() as i32, ch)
            } else {
                (cw, ((cw as f64) / ratio).round() as i32)
            }
        }
    };
    let min_cw = 640.0_f64.max(480.0 * ratio).round() as i32;
    let min_ch = ((min_cw as f64) / ratio).round() as i32;
    if ncw < min_cw || nch < min_ch {
        nch = min_ch;
    }
    ncw = ((nch as f64) * ratio).round() as i32;
    let nw = ncw + fw;
    let nh = nch + fh;
    match edge {
        WMSZ_LEFT | WMSZ_TOPLEFT | WMSZ_BOTTOMLEFT => {
            r.left = r.right - nw;
        }
        _ => {
            r.right = r.left + nw;
        }
    }
    match edge {
        WMSZ_TOP | WMSZ_TOPLEFT | WMSZ_TOPRIGHT => {
            r.top = r.bottom - nh;
        }
        _ => {
            r.bottom = r.top + nh;
        }
    }
}

pub fn icon_from_rgba(width: u32, height: u32, rgba: &[u8]) -> HICON {
    let (w, h) = (width.min(64) as usize, height.min(64) as usize);
    icon_rgba_nearest(width, height, rgba, w, h)
}

fn scaled_icon_from_rgba(rgba: &[u8], width: u32, height: u32, size: usize) -> HICON {
    icon_rgba_nearest(width, height, rgba, size, size)
}

fn icon_rgba_nearest(width: u32, height: u32, rgba: &[u8], w: usize, h: usize) -> HICON {
    if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize || w == 0 || h == 0 {
        return std::ptr::null_mut();
    }
    let mut xor_bits = vec![0u8; w * h * 4];
    let mask_bytes = ((w + 31) / 32) * 4;
    let mut and_bits = vec![0u8; mask_bytes * h];
    for y in 0..h {
        let sy = y * (height as usize) / h;
        for x in 0..w {
            let sx = x * (width as usize) / w;
            let src = (sy * width as usize + sx) * 4;
            let dst = ((h - 1 - y) * w + x) * 4;
            xor_bits[dst] = rgba[src + 2];
            xor_bits[dst + 1] = rgba[src + 1];
            xor_bits[dst + 2] = rgba[src];
            xor_bits[dst + 3] = rgba[src + 3];
            if rgba[src + 3] < 128 {
                let mask_idx = (h - 1 - y) * mask_bytes + x / 8;
                and_bits[mask_idx] |= 0x80 >> (x % 8);
            }
        }
    }
    unsafe { CreateIcon(std::ptr::null_mut(), w as i32, h as i32, 1, 32, and_bits.as_ptr(), xor_bits.as_ptr()) }
}

fn scaled_cursor(rgba: &[u8], w: u32, h: u32, out: u32, hx: u32, hy: u32) -> HCURSOR {
    if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize {
        return std::ptr::null_mut();
    }
    let mut out_rgba = vec![0u8; (out * out * 4) as usize];
    for y in 0..out {
        for x in 0..out {
            let sx = (x * w / out).min(w - 1);
            let sy = (y * h / out).min(h - 1);
            let si = ((sy * w + sx) * 4) as usize;
            let di = ((y * out + x) * 4) as usize;
            out_rgba[di..di + 4].copy_from_slice(&rgba[si..si + 4]);
        }
    }
    let hx_out = ((u64::from(hx) * u64::from(out)) / u64::from(w)) as u32;
    let hy_out = ((u64::from(hy) * u64::from(out)) / u64::from(h)) as u32;
    cursor_from_rgba(out, out, &out_rgba, hx_out, hy_out)
}

fn cursor_from_rgba(width: u32, height: u32, rgba: &[u8], hotspot_x: u32, hotspot_y: u32) -> HCURSOR {
    if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
        return std::ptr::null_mut();
    }
    unsafe {
        let mut bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB as u32,
                ..std::mem::zeroed()
            },
            bmiColors: [std::mem::zeroed::<RGBQUAD>()],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hdc = GetDC(std::ptr::null_mut());
        let hbm_color = CreateDIBSection(hdc, &mut bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let hbm_mask = CreateBitmap(width as i32, height as i32, 1, 1, std::ptr::null());
        if hbm_color.is_null() || hbm_mask.is_null() {
            if !hbm_color.is_null() { DeleteObject(hbm_color); }
            if !hbm_mask.is_null() { DeleteObject(hbm_mask); }
            ReleaseDC(std::ptr::null_mut(), hdc);
            return std::ptr::null_mut();
        }
        let mut and_mask = vec![0u8; ((width as usize + 31) / 32) * 4 * height as usize];
        if !bits.is_null() {
            let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (width * height * 4) as usize);
            for y in 0..height as usize {
                for x in 0..width as usize {
                    let src = (y * width as usize + x) * 4;
                    let out = (y * width as usize + x) * 4;
                    let a = rgba[src + 3];
                    dst[out] = rgba[src + 2];
                    dst[out + 1] = rgba[src + 1];
                    dst[out + 2] = rgba[src];
                    dst[out + 3] = a;
                    if a < 128 {
                        and_mask[y * ((width as usize + 31) / 32) * 4 + x / 8] |= 0x80 >> (x % 8);
                    }
                }
            }
        }
        SetBitmapBits(hbm_mask, (and_mask.len()) as u32, and_mask.as_ptr() as *const c_void);
        let info = ICONINFO {
            fIcon: 0,
            xHotspot: hotspot_x.min(width.saturating_sub(1)),
            yHotspot: hotspot_y.min(height.saturating_sub(1)),
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hcur = CreateIconIndirect(&info);
        DeleteObject(hbm_color);
        DeleteObject(hbm_mask);
        ReleaseDC(std::ptr::null_mut(), hdc);
        hcur
    }
}
