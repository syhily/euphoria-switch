use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::UI::HiDpi::AdjustWindowRectExForDpi;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::GWL_EXSTYLE;
use windows_sys::Win32::UI::WindowsAndMessaging::GWL_STYLE;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowLongW;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows_sys::Win32::UI::WindowsAndMessaging::HWND_TOP;
use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
use windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOZORDER;
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_BOTTOM;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_LEFT;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_RIGHT;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_TOP;

use crate::window::WinWindow;
pub(crate) use crate::window_proc::drain_redraw_needed;
pub(crate) use crate::window_proc::mark_redraw_needed;
pub(crate) use crate::window_proc::set_logical_aspect;

impl WinWindow {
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

    pub(crate) fn client_size_logical(&self) -> (u32, u32) {
        let (cw, ch) = self.client_size();
        // SAFETY: GetDpiForWindow is called with self.hwnd which is a valid window handle.
        let dpi = unsafe { GetDpiForWindow(self.hwnd) }.max(96);
        (logical_from_physical(cw, dpi), logical_from_physical(ch, dpi))
    }

    pub(crate) fn set_logical_position(&mut self, x: i64, y: i64) {
        let scale = self.dpi_scale();
        self.move_to((x as f64 * scale).round() as i64, (y as f64 * scale).round() as i64);
    }
    pub(crate) fn set_logical_size(&self, w: u32, h: u32) {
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

    pub(crate) fn take_redraw_needed(&mut self) -> bool {
        drain_redraw_needed()
    }

    pub(crate) fn check_dpi_changed(&mut self) -> bool {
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
}

pub fn logical_from_physical(px: u32, dpi: u32) -> u32 {
    let dpi = if dpi < 96 { 96 } else { dpi } as u64;
    ((u64::from(px) * 96 + dpi / 2) / dpi).max(1) as u32
}

pub fn physical_from_logical(logical: u32, dpi: u32) -> u32 {
    let dpi = if dpi < 96 { 96 } else { dpi } as u64;
    ((u64::from(logical) * dpi + 48) / 96).max(1) as u32
}

pub fn fit_logical_client_size(w: u32, h: u32, logical: (u32, u32)) -> (u32, u32) {
    let (lw, lh) = (f64::from(logical.0.max(1)), f64::from(logical.1.max(1)));
    let ratio = lw / lh;
    let (mut tw, mut th) = (f64::from(w.max(1)), f64::from(h.max(1)));
    if tw / th > ratio {
        tw = th * ratio;
    } else {
        th = tw / ratio;
    }
    (tw.round().max(16.0) as u32, th.round().max(16.0) as u32)
}

pub fn aspect_clamped_client_size(cw: i32, ch: i32, logical: (i32, i32), edge: u32) -> (i32, i32) {
    let (lw, lh) = (logical.0.max(1) as f64, logical.1.max(1) as f64);
    let ratio = lw / lh;
    let cw = f64::from(cw.max(1));
    let ch = f64::from(ch.max(1));
    let (mut ncw, mut nch) = match edge {
        WMSZ_LEFT | WMSZ_RIGHT => (cw, cw / ratio),
        WMSZ_TOP | WMSZ_BOTTOM => (ch * ratio, ch),
        _ => {
            if cw / ch >= ratio {
                (ch * ratio, ch)
            } else {
                (cw, cw / ratio)
            }
        }
    };
    let min_cw = (lw * 0.3125).max(320.0).round();
    let min_ch = (min_cw / ratio).round();
    if ncw < min_cw || nch < min_ch {
        let scale = (min_cw / ncw).max(min_ch / nch);
        ncw *= scale;
        nch *= scale;
    }
    (ncw.round().max(1.0) as i32, nch.round().max(1.0) as i32)
}
