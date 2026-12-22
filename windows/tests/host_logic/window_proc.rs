use euphoria_windows::window_proc::aspect_clamped_client_size;
use euphoria_windows::window_proc::fit_logical_client_size;
use euphoria_windows::window_proc::logical_from_physical;
use euphoria_windows::window_proc::mouse_button_for_message;
use euphoria_windows::window_proc::physical_from_logical;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_CANCELMODE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_MBUTTONDBLCLK;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONDBLCLK;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_BOTTOM;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_BOTTOMLEFT;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_BOTTOMRIGHT;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_LEFT;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_RIGHT;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_TOP;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_TOPLEFT;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_TOPRIGHT;

#[test]
fn dpi_logical_physical_roundtrip() {
    for dpi in [96u32, 120, 144, 192, 240] {
        let phys = physical_from_logical(1024, dpi);
        assert_eq!(phys, 1024 * dpi / 96);
        let back = logical_from_physical(phys, dpi);
        assert!((i64::from(back) - 1024).abs() <= 1, "dpi={dpi} back={back}");
    }
    assert_eq!(physical_from_logical(1024, 144), 1536);
    assert_eq!(physical_from_logical(1024, 192), 2048);
}

#[test]
fn sizing_keeps_aspect_on_every_edge() {
    for edge in [
        WMSZ_LEFT,
        WMSZ_RIGHT,
        WMSZ_TOP,
        WMSZ_BOTTOM,
        WMSZ_TOPLEFT,
        WMSZ_TOPRIGHT,
        WMSZ_BOTTOMLEFT,
        WMSZ_BOTTOMRIGHT,
    ] {
        for (cw, ch) in [(1921, 900), (400, 1800), (100, 100), (2000, 1400)] {
            let (ow, oh) = aspect_clamped_client_size(cw, ch, (1024, 768), edge);
            let err = (f64::from(ow) / f64::from(oh) - 4.0 / 3.0).abs();
            assert!(err < 0.002, "edge={edge} ({cw},{ch}) -> ({ow},{oh}) ratio err {err}");
            assert!(ow >= 320 && oh >= 240);
        }
    }
}

#[test]
fn double_click_messages_map_to_button_presses() {
    assert_eq!(mouse_button_for_message(WM_LBUTTONDBLCLK), Some(("MOUSE_L", true)));
    assert_eq!(mouse_button_for_message(WM_RBUTTONDBLCLK), Some(("MOUSE_R", true)));
    assert_eq!(mouse_button_for_message(WM_MBUTTONDBLCLK), Some(("MOUSE_M", true)));
    assert_eq!(mouse_button_for_message(WM_LBUTTONUP), Some(("MOUSE_L", false)));
    assert_eq!(mouse_button_for_message(WM_MOUSEMOVE), None);
    assert_eq!(mouse_button_for_message(WM_CANCELMODE), None);
}

#[test]
fn fit_logical_client_size_preserves_ratio() {
    assert_eq!(fit_logical_client_size(1920, 1080, (1024, 768)), (1440, 1080));
    assert_eq!(fit_logical_client_size(1024, 1024, (1024, 768)), (1024, 768));
}
