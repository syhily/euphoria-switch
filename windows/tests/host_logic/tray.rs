use euphoria_windows::tray::TrayEventKind;
use euphoria_windows::tray::callback_kind_for_message;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_CONTEXTMENU;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP;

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
