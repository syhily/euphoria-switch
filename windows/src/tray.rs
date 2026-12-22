use std::collections::HashMap;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::UI::Shell::NIF_ICON;
use windows_sys::Win32::UI::Shell::NIF_INFO;
use windows_sys::Win32::UI::Shell::NIF_MESSAGE;
use windows_sys::Win32::UI::Shell::NIF_TIP;
use windows_sys::Win32::UI::Shell::NIM_ADD;
use windows_sys::Win32::UI::Shell::NIM_DELETE;
use windows_sys::Win32::UI::Shell::NIM_MODIFY;
use windows_sys::Win32::UI::Shell::NOTIFYICONDATAW;
use windows_sys::Win32::UI::Shell::Shell_NotifyIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::AppendMenuW;
use windows_sys::Win32::UI::WindowsAndMessaging::CreatePopupMenu;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyIcon;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyMenu;
use windows_sys::Win32::UI::WindowsAndMessaging::GetCursorPos;
use windows_sys::Win32::UI::WindowsAndMessaging::GetForegroundWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;
use windows_sys::Win32::UI::WindowsAndMessaging::HMENU;
use windows_sys::Win32::UI::WindowsAndMessaging::IDI_APPLICATION;
use windows_sys::Win32::UI::WindowsAndMessaging::LoadIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_CHECKED;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_GRAYED;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_POPUP;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_SEPARATOR;
use windows_sys::Win32::UI::WindowsAndMessaging::MF_STRING;
use windows_sys::Win32::UI::WindowsAndMessaging::PostMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::TPM_LEFTBUTTON;
use windows_sys::Win32::UI::WindowsAndMessaging::TPM_NONOTIFY;
use windows_sys::Win32::UI::WindowsAndMessaging::TPM_RETURNCMD;
use windows_sys::Win32::UI::WindowsAndMessaging::TrackPopupMenu;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_CONTEXTMENU;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONDOWN;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP;

pub const TRAY_CALLBACK_MSG: u32 = 0x040a;
pub const TRAY_ICON_UID: u32 = 0x007b;
pub const TRAY_POPUP_RETURN_MSG: u32 = 0x040b;
pub const TRAY_CMD_RESTORE_DIRECT: i64 = 0x7f01;

pub enum MenuSelection {
    Code(i64),
    CloseSubmenu,
}

pub struct MenuPopupResult {
    pub command: Option<i64>,
    pub restore_direct: bool,
}

pub struct WinTray {
    hwnd: HWND,
    installed: bool,
    icon: HICON,
    default_icon: HICON,
    last_activate: Option<std::time::Instant>,
    balloon_shown: bool,
    tip: Vec<u16>,
}

impl WinTray {
    pub fn new(hwnd: HWND) -> Self {
        Self {
            hwnd,
            installed: false,
            icon: std::ptr::null_mut(),
            default_icon: {
                // SAFETY: LoadIconW from the current module's RT_GROUP_ICON resource ID 1 returns a shared icon.
                #[allow(clippy::manual_dangling_ptr)]
                unsafe {
                    let hinst = windows_sys::Win32::System::LibraryLoader::GetModuleHandleW(std::ptr::null());
                    let h = LoadIconW(hinst, 1usize as *const u16);
                    if h.is_null() {
                        LoadIconW(std::ptr::null_mut(), IDI_APPLICATION)
                    } else {
                        h
                    }
                }
            },
            last_activate: None,
            balloon_shown: false,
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
        let mut owned_hicon: Option<HICON> = None;
        if let Some(h) = icon_hicon {
            owned_hicon = Some(h);
        }

        let icon_handle = if let Some(h) = owned_hicon {
            h
        } else if !self.icon.is_null() {
            self.icon
        } else if !self.default_icon.is_null() {
            self.default_icon
        } else {
            // SAFETY: LoadIconW with null instance and IDI_APPLICATION returns a shared system icon.
            unsafe { LoadIconW(std::ptr::null_mut(), IDI_APPLICATION) }
        };

        let tip_changed = self.tip != tip;
        let icon_changed = owned_hicon.is_some();

        // SAFETY: self.hwnd is a valid window handle; Shell_NotifyIconW takes a stack NOTIFYICONDATAW by value.
        unsafe {
            if enabled && !self.installed {
                let nid = self.nid(icon_handle);
                if Shell_NotifyIconW(NIM_ADD, &nid) == 0 {
                    log::error!("Shell_NotifyIconW(NIM_ADD) failed; using classic icon handle retry");
                    let retry = self.nid(LoadIconW(std::ptr::null_mut(), IDI_APPLICATION));
                    if Shell_NotifyIconW(NIM_ADD, &retry) == 0 {
                        log::error!("Shell_NotifyIconW(NIM_ADD) failed twice");
                        return;
                    }
                }
                self.installed = true;
                self.balloon_shown = false;
                self.tip = tip;
                if let Some(h) = owned_hicon.take() {
                    self.icon = h;
                }
                log::info!(
                    "tray icon NIM_ADD succeeded (hwnd={:p}, uid={})",
                    self.hwnd,
                    TRAY_ICON_UID
                );
                self.show_balloon();
                return;
            }

            if let Some(h) = owned_hicon {
                if !self.icon.is_null() {
                    let _ = DestroyIcon(self.icon);
                }
                self.icon = h;
            }

            if enabled && self.installed {
                if tip_changed || icon_changed {
                    let nid = self.nid(icon_handle);
                    if Shell_NotifyIconW(NIM_MODIFY, &nid) == 0 {
                        log::warn!("Shell_NotifyIconW(NIM_MODIFY) failed");
                    }
                    self.tip = tip;
                }
                if !self.balloon_shown {
                    self.show_balloon();
                }
            } else if !enabled && self.installed {
                self.remove_icon();
            }
        }
    }

    pub fn set_default_icon(&mut self, icon: HICON) {
        if self.default_icon != icon {
            self.default_icon = icon;
        }
    }

    pub fn try_mark_activate(&mut self) -> bool {
        if let Some(last) = self.last_activate
            && last.elapsed() < std::time::Duration::from_millis(300)
        {
            return false;
        }
        self.last_activate = Some(std::time::Instant::now());
        true
    }

    pub fn show_balloon(&mut self) {
        if !self.installed || self.balloon_shown {
            return;
        }
        // SAFETY: stack NOTIFYICONDATAW buffer is valid for NIM_MODIFY and pointers are not retained by Shell.
        unsafe {
            let mut nid = self.nid(std::ptr::null_mut());
            nid.uFlags = NIF_INFO;
            let title = wide("Euphoria HD 已最小化到托盘");
            for (dst, src) in nid.szInfoTitle.iter_mut().zip(title) {
                *dst = src;
            }
            let body = wide("左键单击本托盘图标即可恢复游戏窗口；也可按 Ctrl+Alt+E 随时唤出。右键可打开菜单。");
            for (dst, src) in nid.szInfo.iter_mut().zip(body) {
                *dst = src;
            }
            nid.Anonymous.uTimeout = 8000;
            nid.dwInfoFlags = 1;
            let _ = Shell_NotifyIconW(NIM_MODIFY, &nid);
            self.balloon_shown = true;
        }
    }

    pub fn remove_icon(&mut self) {
        self.balloon_shown = false;
        if self.installed {
            // SAFETY: nid is initialized with cbSize, hWnd, and uID matching the installed notification icon for
            // NIM_DELETE.
            unsafe {
                let nid = self.nid(std::ptr::null_mut());
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid);
            }
            self.installed = false;
        }
    }

    fn nid(&self, icon: HICON) -> NOTIFYICONDATAW {
        // SAFETY: NOTIFYICONDATAW is a plain-old-data Win32 struct for which all-zero initialization is valid before
        // setting required fields.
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
        let msg = (lparam & 0xffff) as u32;
        callback_kind_for_message(msg)
    }

    pub fn show_menu(
        &self,
        items: &[yu_gfx::MenuItemInfo],
        children_of: &dyn Fn(&[u8]) -> Vec<yu_gfx::MenuItemInfo>,
    ) -> Option<MenuPopupResult> {
        // SAFETY: self.hwnd is a valid owner window and popup menu handles are destroyed after TrackPopupMenu returns
        // synchronously.
        unsafe {
            let mut lookup: HashMap<usize, Option<i64>> = HashMap::new();
            let mut submenus: Vec<HMENU> = Vec::new();
            let menu = build_popup(items, children_of, &mut lookup, &mut submenus, true);
            if menu.is_null() {
                return None;
            }

            let mut pt = POINT { x: 0, y: 0 };
            GetCursorPos(&mut pt);
            log::info!("opening tray popup menu at ({}, {}), hwnd={:p}", pt.x, pt.y, self.hwnd);
            let cur_tid = windows_sys::Win32::System::Threading::GetCurrentThreadId();
            let fg = GetForegroundWindow();
            let fg_tid = GetWindowThreadProcessId(fg, std::ptr::null_mut());
            if fg_tid != 0 && fg_tid != cur_tid {
                windows_sys::Win32::System::Threading::AttachThreadInput(cur_tid, fg_tid, 1);
            }
            SetForegroundWindow(self.hwnd);
            let cmd = TrackPopupMenu(
                menu,
                TPM_RETURNCMD | TPM_LEFTBUTTON | TPM_NONOTIFY,
                pt.x,
                pt.y,
                0,
                self.hwnd,
                std::ptr::null(),
            );
            log::info!("tray popup menu closed with command {cmd}");
            if fg_tid != 0 && fg_tid != cur_tid {
                windows_sys::Win32::System::Threading::AttachThreadInput(cur_tid, fg_tid, 0);
            }
            PostMessageW(self.hwnd, TRAY_POPUP_RETURN_MSG, 0, 0);
            for sub in submenus {
                let _ = DestroyMenu(sub);
            }
            let _ = DestroyMenu(menu);
            if cmd == 0 {
                return None;
            }
            if cmd as i64 == TRAY_CMD_RESTORE_DIRECT {
                return Some(MenuPopupResult {
                    command: None,
                    restore_direct: true,
                });
            }
            let out = lookup.get(&(cmd as usize)).copied().flatten();
            Some(MenuPopupResult {
                command: out,
                restore_direct: false,
            })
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
    // SAFETY: CreatePopupMenu creates a menu owned by the caller, and string buffers in item.name live for each
    // AppendMenuW call.
    unsafe {
        let menu = CreatePopupMenu();
        if menu.is_null() {
            return menu;
        }
        if is_root {
            let label = wide("恢复游戏窗口(&R)\tCtrl+Alt+E");
            AppendMenuW(menu, MF_STRING, TRAY_CMD_RESTORE_DIRECT as usize, label.as_ptr());
            AppendMenuW(menu, MF_SEPARATOR, 0, std::ptr::null());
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
        item.code as usize & 0xffff
    } else {
        let mut h: u32 = 0x811c_9dc5;
        for &b in &item.id {
            h ^= u32::from(b);
            h = h.wrapping_mul(0x0100_0193);
        }
        (h as usize & 0x7fff).max(1)
    };
    let mut id = base.max(1);
    while lookup.contains_key(&id)
        && lookup.get(&id).copied().flatten() != (if item.code != 0 { Some(item.code) } else { None })
    {
        id = (id & 0xffff).wrapping_add(1).max(1) | 0x10000;
    }
    lookup.insert(id, if item.code != 0 { Some(item.code) } else { None });
    id
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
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

impl Drop for WinTray {
    fn drop(&mut self) {
        self.remove_icon();
        // SAFETY: icon and default_icon are owned HICON handles created by this process and not referenced elsewhere.
        unsafe {
            if !self.icon.is_null() {
                let _ = DestroyIcon(self.icon);
                self.icon = std::ptr::null_mut();
            }
            if !self.default_icon.is_null() {
                let _ = DestroyIcon(self.default_icon);
                self.default_icon = std::ptr::null_mut();
            }
        }
    }
}

pub fn callback_kind_for_message(msg: u32) -> Option<TrayEventKind> {
    match msg {
        WM_LBUTTONDOWN => Some(TrayEventKind::LeftDown),
        WM_LBUTTONUP | 0x0400 | 0x0401 => Some(TrayEventKind::LeftUp),
        WM_LBUTTONDBLCLK => Some(TrayEventKind::DoubleClick),
        WM_RBUTTONUP | WM_RBUTTONDOWN | WM_CONTEXTMENU => Some(TrayEventKind::ContextMenu),
        _ => None,
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {

    use windows_sys::Win32::UI::WindowsAndMessaging::WM_CONTEXTMENU;
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK;
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN;
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP;
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;
    use windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP;

    use super::TrayEventKind;
    use super::callback_kind_for_message;

    #[test]
    fn tray_callbacks_cover_mouse_v4_and_keyboard() {
        assert_eq!(callback_kind_for_message(WM_LBUTTONUP), Some(TrayEventKind::LeftUp));
        assert_eq!(callback_kind_for_message(WM_LBUTTONDOWN), Some(TrayEventKind::LeftDown));
        assert_eq!(callback_kind_for_message(0x0400), Some(TrayEventKind::LeftUp));
        assert_eq!(callback_kind_for_message(0x0401), Some(TrayEventKind::LeftUp));
        assert_eq!(
            callback_kind_for_message(WM_LBUTTONDBLCLK),
            Some(TrayEventKind::DoubleClick)
        );
        assert_eq!(
            callback_kind_for_message(WM_RBUTTONUP),
            Some(TrayEventKind::ContextMenu)
        );
        assert_eq!(
            callback_kind_for_message(WM_CONTEXTMENU),
            Some(TrayEventKind::ContextMenu)
        );
        assert_eq!(callback_kind_for_message(WM_MOUSEMOVE), None);
    }

    #[test]
    fn tray_event_kind_is_copy_comparable() {
        assert_eq!(TrayEventKind::LeftUp, TrayEventKind::LeftUp);
    }
}
