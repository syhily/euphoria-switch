use std::collections::HashMap;

use windows_sys::Win32::Foundation::{HWND, POINT};
use windows_sys::Win32::UI::Shell::{
    NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NIM_MODIFY, NIM_SETVERSION, NOTIFYICONDATAW, Shell_NotifyIconW,
};
use windows_sys::Win32::UI::WindowsAndMessaging::*;

pub const TRAY_CALLBACK_MSG: u32 = 0x040a;
pub const TRAY_ICON_UID: u32 = 0x007b;
pub const TRAY_POPUP_RETURN_MSG: u32 = 0x040b;

pub enum MenuSelection {
    Code(i64),
    CloseSubmenu,
}

pub struct MenuPopupResult {
    pub command: Option<i64>,
}

pub struct WinTray {
    hwnd: HWND,
    installed: bool,
    icon: HICON,
    tip: Vec<u16>,
}

impl WinTray {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            installed: false,
            icon: std::ptr::null_mut(),
            tip: wide("Euphoria HD"),
        }
    }

    pub fn is_installed(&self) -> bool {
        self.installed
    }

    pub fn sync(&mut self, enabled: bool, tip_text: &[u8], icon_hicon: Option<HICON>) {
        let mut tip = if tip_text.is_empty() {
            wide("Euphoria HD")
        } else {
            wide_cp932_or_ascii(tip_text)
        };
        if tip.len() > 127 {
            tip.truncate(127);
            tip.push(0);
        }
        self.tip = tip;
        if let Some(h) = icon_hicon {
            if !self.icon.is_null() {
                unsafe {
                    let _ = DestroyIcon(self.icon);
                }
            }
            self.icon = h;
        }

        let icon_handle = if self.icon.is_null() {
            unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) }
        } else {
            self.icon
        };

        unsafe {
            if enabled && !self.installed {
                let mut nid = self.nid(icon_handle);
                if Shell_NotifyIconW(NIM_ADD, &nid) != 0 {
                    self.installed = true;
                    nid.Anonymous.uVersion = 4;
                    let _ = Shell_NotifyIconW(NIM_SETVERSION, &nid);
                }
            } else if enabled && self.installed {
                let nid = self.nid(icon_handle);
                let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            } else if !enabled && self.installed {
                self.remove_icon();
            }
        }
    }

    pub fn remove_icon(&mut self) {
        if self.installed {
            unsafe {
                let nid = self.nid(std::ptr::null_mut());
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.installed = false;
        }
    }

    fn nid(&self, icon: HICON) -> NOTIFYICONDATAW {
        let mut nid: NOTIFYICONDATAW = unsafe { std::mem::zeroed() };
        nid.cbSize = std::mem::size_of::<NOTIFYICONDATAW>() as u32;
        nid.hWnd = self.hwnd;
        nid.uID = TRAY_ICON_UID;
        nid.uFlags = NIF_MESSAGE | NIF_ICON | NIF_TIP;
        nid.uCallbackMessage = TRAY_CALLBACK_MSG;
        nid.hIcon = icon;
        for (i, &u) in self.tip.iter().take(128).enumerate() {
            nid.szTip[i] = u;
        }
        nid
    }

    pub fn handle_callback(&self, lparam: usize) -> Option<TrayEventKind> {
        let msg = (lparam & 0xFFFF) as u32;
        match msg {
            WM_LBUTTONDOWN => Some(TrayEventKind::LeftDown),
            WM_LBUTTONDBLCLK => Some(TrayEventKind::DoubleClick),
            WM_RBUTTONUP => Some(TrayEventKind::ContextMenu),
            WM_CONTEXTMENU => Some(TrayEventKind::ContextMenu),
            _ => None,
        }
    }

    pub fn show_menu(
        &self,
        items: &[yu_gfx::MenuItemInfo],
        children_of: &dyn Fn(&[u8]) -> Vec<yu_gfx::MenuItemInfo>,
    ) -> Option<MenuPopupResult> {
        unsafe {
            let mut lookup: HashMap<usize, Option<i64>> = HashMap::new();
            let mut submenus: Vec<HMENU> = Vec::new();
            let menu = build_popup(items, children_of, &mut lookup, &mut submenus, true);
            if menu.is_null() {
                return None;
            }

            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_RIGHTBUTTON | TPM_NONOTIFY,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                std::ptr::null(),
            );
            PostMessageW(self.hwnd, TRAY_POPUP_RETURN_MSG, 0, 0);
            for sub in submenus {
                let _ = DestroyMenu(sub);
            }
            let _ = DestroyMenu(menu);
            if cmd == 0 {
                return None;
            }
            let out = lookup.get(&(cmd as usize)).copied().flatten();
            if out.is_none() {
                log::warn!("tray menu selection {cmd} did not resolve to a MENU CODE");
            }
            Some(MenuPopupResult { command: out })
        }
    }
}

unsafe fn build_popup(
    items: &[yu_gfx::MenuItemInfo],
    children_of: &dyn Fn(&[u8]) -> Vec<yu_gfx::MenuItemInfo>,
    lookup: &mut HashMap<usize, Option<i64>>,
    submenus: &mut Vec<HMENU>,
    is_root: bool,
) -> HMENU {
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return menu;
        }
        for item in items {
            if item.is_separator {
                AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
                continue;
            }
            let label = wide(&localized_menu_label(&item.name, &item.id));
            let mut flags: u32 = MF_STRING;
            if !item.enabled {
                flags |= MF_GRAYED;
            }
            if item.check {
                flags |= MF_CHECKED;
            }
            if item.has_children {
                let sub = build_popup(&children_of(&item.id), children_of, lookup, submenus, false);
                if !sub.is_null() {
                    AppendMenuW(menu, flags | MF_POPUP, sub as usize, label.as_ptr());
                    submenus.push(sub);
                    continue;
                }
            }
            let cmd_id = allocate_command_id(item, is_root, lookup);
            AppendMenuW(menu, flags, cmd_id, label.as_ptr());
        }
        menu
    }
}

fn allocate_command_id(item: &yu_gfx::MenuItemInfo, _is_root: bool, lookup: &mut HashMap<usize, Option<i64>>) -> usize {
    let base = if item.code > 0 {
        item.code as usize & 0xFFFF
    } else {
        let mut h: u32 = 0x811c_9dc5;
        for &b in &item.id {
            h ^= u32::from(b);
            h = h.wrapping_mul(0x0100_0193);
        }
        (h as usize & 0x7fff).max(1)
    };
    let mut id = base.max(1);
    while lookup.contains_key(&id) && lookup.get(&id).copied().flatten() != (if item.code != 0 { Some(item.code) } else { None }) {
        id = (id & 0xffff).wrapping_add(1).max(1) | 0x10000;
    }
    lookup.insert(id, if item.code != 0 { Some(item.code) } else { None });
    id
}

#[derive(Clone, Copy, Debug)]
pub enum TrayEventKind {
    LeftDown,
    LeftUp,
    DoubleClick,
    ContextMenu,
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
        _ => text,
    }
}

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

fn wide_cp932_or_ascii(bytes: &[u8]) -> Vec<u16> {
    let text = if bytes.iter().all(|&b| b < 0x80) {
        String::from_utf8_lossy(bytes).into_owned()
    } else {
        cp932_to_string(bytes)
    };
    wide(&text)
}

fn cp932_to_string(bytes: &[u8]) -> String {
    yu_format::Codec::Cp932
        .decode(bytes, b"tray-menu")
        .unwrap_or_else(|_| String::from_utf8_lossy(bytes).into_owned())
}
