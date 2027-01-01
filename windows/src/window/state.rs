use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::GetMonitorInfoW;
use windows_sys::Win32::Graphics::Gdi::MONITOR_DEFAULTTONEAREST;
use windows_sys::Win32::Graphics::Gdi::MONITORINFO;
use windows_sys::Win32::Graphics::Gdi::MonitorFromWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::BringWindowToTop;
use windows_sys::Win32::UI::WindowsAndMessaging::FLASHW_ALL;
use windows_sys::Win32::UI::WindowsAndMessaging::FLASHW_STOP;
use windows_sys::Win32::UI::WindowsAndMessaging::FLASHW_TIMERNOFG;
use windows_sys::Win32::UI::WindowsAndMessaging::FLASHWINFO;
use windows_sys::Win32::UI::WindowsAndMessaging::FlashWindowEx;
use windows_sys::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE;
use windows_sys::Win32::UI::WindowsAndMessaging::GWL_STYLE;
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongW;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows_sys::Win32::UI::WindowsAndMessaging::HWND_TOP;
use windows_sys::Win32::UI::WindowsAndMessaging::OpenIcon;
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
use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowLongPtrW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos;
use windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_MAXIMIZEBOX;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_OVERLAPPEDWINDOW;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_SIZEBOX;

use crate::window::WinWindow;
pub(crate) use crate::window_proc::logical_aspect;
pub(crate) use crate::window_proc::mark_redraw_needed;

impl WinWindow {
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

    pub(crate) fn center_on_work_area(&mut self) {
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

    pub(crate) fn set_frame_options(&mut self, resizeable: bool, max_btn: bool) {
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
    pub(crate) fn restore_from_tray_window(&mut self) {
        self.apply_minimize_mode(0);
        mark_redraw_needed();
    }
}
