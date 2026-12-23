use std::ffi::c_void;

use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::UI::HiDpi::GetDpiForWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyCursor;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
use windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR;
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
use windows_sys::Win32::UI::WindowsAndMessaging::LoadCursorW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetCursor;
use windows_sys::Win32::UI::WindowsAndMessaging::ShowCursor;

use crate::cursor::CursorChoice;
use crate::cursor::arrow_handle;
use crate::cursor::cursor_choice;
use crate::cursor::cursor_from_rgba;
use crate::cursor::hash_rgba;
use crate::cursor::scaled_cursor_bilinear;
use crate::window::WinWindow;
use crate::window_proc::set_current_cursor_handle;

impl WinWindow {
    pub fn install_builtin_cursors(&mut self, normal: Option<(u32, u32, Vec<u8>)>, click: Option<(u32, u32, Vec<u8>)>) {
        self.cursor_source_normal = normal;
        self.cursor_source_click = click;
        self.rebuild_builtin_cursors();
    }

    pub(crate) fn rebuild_builtin_cursors(&mut self) {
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

    pub(crate) fn dpi_scale(&self) -> f64 {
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
}
