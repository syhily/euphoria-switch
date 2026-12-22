use std::cell::RefCell;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Foundation::LPARAM;
use windows_sys::Win32::Foundation::LRESULT;
use windows_sys::Win32::Foundation::POINT;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Foundation::WPARAM;
use windows_sys::Win32::Graphics::Gdi::BeginPaint;
use windows_sys::Win32::Graphics::Gdi::ClientToScreen;
use windows_sys::Win32::Graphics::Gdi::EndPaint;
use windows_sys::Win32::Graphics::Gdi::PAINTSTRUCT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::ReleaseCapture;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetCapture;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::TME_LEAVE;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::TRACKMOUSEEVENT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::TrackMouseEvent;
use windows_sys::Win32::UI::WindowsAndMessaging::DefWindowProcW;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;
use windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR;
use windows_sys::Win32::UI::WindowsAndMessaging::HTCLIENT;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_ARROW;
use windows_sys::Win32::UI::WindowsAndMessaging::IsIconic;
use windows_sys::Win32::UI::WindowsAndMessaging::IsZoomed;
use windows_sys::Win32::UI::WindowsAndMessaging::LoadCursorW;
use windows_sys::Win32::UI::WindowsAndMessaging::MA_ACTIVATE;
use windows_sys::Win32::UI::WindowsAndMessaging::MINMAXINFO;
use windows_sys::Win32::UI::WindowsAndMessaging::PostQuitMessage;
use windows_sys::Win32::UI::WindowsAndMessaging::SC_CLOSE;
use windows_sys::Win32::UI::WindowsAndMessaging::SC_MAXIMIZE;
use windows_sys::Win32::UI::WindowsAndMessaging::SC_MINIMIZE;
use windows_sys::Win32::UI::WindowsAndMessaging::SC_RESTORE;
use windows_sys::Win32::UI::WindowsAndMessaging::SIZE_MAXIMIZED;
use windows_sys::Win32::UI::WindowsAndMessaging::SIZE_MINIMIZED;
use windows_sys::Win32::UI::WindowsAndMessaging::SIZE_RESTORED;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOACTIVATE;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOZORDER;
use windows_sys::Win32::UI::WindowsAndMessaging::SetCursor;
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos;
use windows_sys::Win32::UI::WindowsAndMessaging::WA_INACTIVE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_ACTIVATE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_ACTIVATEAPP;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_CANCELMODE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_CHAR;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_COMMAND;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_DESTROY;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_DISPLAYCHANGE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_DPICHANGED;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_ERASEBKGND;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_EXITSIZEMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_GETMINMAXINFO;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_HOTKEY;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_KEYDOWN;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_KEYUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_KILLFOCUS;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDBLCLK;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONDOWN;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_LBUTTONUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_MBUTTONDBLCLK;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_MBUTTONDOWN;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_MBUTTONUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEACTIVATE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEMOVE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_MOUSEWHEEL;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_PAINT;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONDBLCLK;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONDOWN;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_RBUTTONUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SETCURSOR;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SETFOCUS;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SHOWWINDOW;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SIZE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SIZING;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SYSCOMMAND;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SYSKEYDOWN;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_SYSKEYUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_XBUTTONDOWN;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_XBUTTONUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_BOTTOM;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_BOTTOMLEFT;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_LEFT;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_RIGHT;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_TOP;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_TOPLEFT;
use windows_sys::Win32::UI::WindowsAndMessaging::WMSZ_TOPRIGHT;

use crate::tray::TrayEventKind;

#[derive(Clone, Copy, Debug)]
pub struct ClientPoint {
    pub x: f64,
    pub y: f64,
}

#[derive(Clone, Debug)]
pub enum RawInputEvent {
    Quit,
    Key {
        vk: u16,
        down: bool,
        repeat: bool,
    },
    MouseMoved {
        point: ClientPoint,
    },
    MouseButton {
        button: &'static str,
        down: bool,
        point: ClientPoint,
    },
    Wheel {
        delta: i32,
    },
    FocusLost,
    HostMinimizeButton,
    HostMaximizeToggle,
    HostRestoreButton,
    WindowMinimizedState(bool),
    WindowActiveState(bool),
    AppActiveState(bool),
    HostMenuCommand(i64),
    Tray(TrayEventKind),
    ClosePopupMenu,
}

pub const IDM_RESET_WINDOW_SIZE: u32 = 0x7531;

pub fn mouse_button_for_message(msg: u32) -> Option<(&'static str, bool)> {
    match msg {
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => Some(("MOUSE_L", true)),
        WM_LBUTTONUP => Some(("MOUSE_L", false)),
        WM_RBUTTONDOWN | WM_RBUTTONDBLCLK => Some(("MOUSE_R", true)),
        WM_RBUTTONUP => Some(("MOUSE_R", false)),
        WM_MBUTTONDOWN | WM_MBUTTONDBLCLK => Some(("MOUSE_M", true)),
        WM_MBUTTONUP => Some(("MOUSE_M", false)),
        _ => None,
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

thread_local! {
    static EVENTS: RefCell<Vec<RawInputEvent>> = const { RefCell::new(Vec::new()) };
    static CUR_HCURSOR: RefCell<isize> = const { RefCell::new(0) };
    static LOGICAL_ASPECT: RefCell<(i32, i32)> = const { RefCell::new((1024, 768)) };
    static TRACKING_LEAVE: RefCell<bool> = const { RefCell::new(false) };
    static REDRAW_NEEDED: RefCell<bool> = const { RefCell::new(true) };
}

pub(crate) fn drain_events() -> Vec<RawInputEvent> {
    EVENTS.with(|q| std::mem::take(&mut *q.borrow_mut()))
}

pub(crate) fn drain_redraw_needed() -> bool {
    REDRAW_NEEDED.with(|r| std::mem::take(&mut *r.borrow_mut()))
}

pub(crate) fn set_current_cursor_handle(handle: isize) {
    CUR_HCURSOR.with(|c| *c.borrow_mut() = handle);
}

pub(crate) fn logical_aspect() -> (i32, i32) {
    LOGICAL_ASPECT.with(|a| *a.borrow())
}

pub(crate) fn set_logical_aspect(width: u32, height: u32) {
    if width > 0 && height > 0 {
        LOGICAL_ASPECT.with(|a| *a.borrow_mut() = (width as i32, height as i32));
    }
}

pub(crate) fn mark_redraw_needed() {
    REDRAW_NEEDED.with(|r| *r.borrow_mut() = true);
}

pub(crate) fn push_event(ev: RawInputEvent) {
    EVENTS.with(|q| q.borrow_mut().push(ev));
}

pub(crate) unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    match msg {
        WM_CLOSE => {
            push_event(RawInputEvent::Quit);
            return 0;
        }
        WM_HOTKEY => {
            if wparam as i32 == crate::window::HOTKEY_SHOW_GAME {
                log::info!("WM_HOTKEY Ctrl+Alt+E received in wnd_proc");
                push_event(RawInputEvent::Tray(TrayEventKind::LeftDown));
            }
            return 0;
        }
        crate::tray::TRAY_CALLBACK_MSG => {
            let sub = (lparam & 0xffff) as u32;
            log::info!("tray callback message received in wnd_proc: sub={sub:#x} lparam={lparam:#x}");
            if let Some(kind) = crate::tray::callback_kind_for_message(sub) {
                push_event(RawInputEvent::Tray(kind));
            }
            return 0;
        }
        crate::tray::TRAY_POPUP_RETURN_MSG => {
            push_event(RawInputEvent::ClosePopupMenu);
            return 0;
        }
        WM_DESTROY => {
            // SAFETY: PostQuitMessage posts WM_QUIT to the message loop of the current thread without touching
            // pointers.
            unsafe { PostQuitMessage(0) };
            return 0;
        }
        WM_ERASEBKGND => return 1,
        WM_PAINT => {
            // SAFETY: ps is a stack PAINTSTRUCT buffer passed to BeginPaint/EndPaint paired on the same hwnd.
            unsafe {
                let mut ps = std::mem::zeroed::<PAINTSTRUCT>();
                BeginPaint(hwnd, &mut ps);
                EndPaint(hwnd, &ps);
            }
            mark_redraw_needed();
            return 0;
        }
        WM_COMMAND => {
            let id = (wparam as u32) & 0xffff;
            if id != 0 {
                if id == IDM_RESET_WINDOW_SIZE {
                    push_event(RawInputEvent::HostMenuCommand(i64::from(IDM_RESET_WINDOW_SIZE)));
                } else {
                    push_event(RawInputEvent::HostMenuCommand(i64::from(id)));
                }
            }
            return 0;
        }
        WM_SYSCOMMAND => {
            let cmd = (wparam as u32) & 0xfff0;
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
                // SAFETY: caller checked rect is non-null and lparam carries a RECT pointer valid for the duration of
                // WM_SIZING.
                unsafe {
                    adjust_sizing_rect(hwnd, edge, &mut *rect);
                }
                return 1;
            }
        }
        WM_GETMINMAXINFO => {
            let mmi = lparam as *mut MINMAXINFO;
            if !mmi.is_null() {
                // SAFETY: caller checked mmi is non-null and lparam carries a MINMAXINFO pointer valid for
                // WM_GETMINMAXINFO.
                unsafe {
                    let (lw, lh) = LOGICAL_ASPECT.with(|a| *a.borrow());
                    if lw > 0 && lh > 0 {
                        let (min_cw, _) = aspect_clamped_client_size(320, 240, (lw, lh), WMSZ_RIGHT);
                        let min_ch = ((min_cw as f64) * lh as f64 / lw as f64).round() as i32;
                        let (frame_w, frame_h) = client_border_size(hwnd);
                        (*mmi).ptMinTrackSize = POINT {
                            x: min_cw + frame_w,
                            y: min_ch + frame_h,
                        };
                    }
                }
            }
        }
        0x02a3 => {
            TRACKING_LEAVE.with(|t| *t.borrow_mut() = false);
            // SAFETY: LoadCursorW with IDC_ARROW returns a valid shared system cursor set only for the thread message
            // loop.
            unsafe {
                let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
                CUR_HCURSOR.with(|c| *c.borrow_mut() = arrow as isize);
                SetCursor(arrow);
            }
            return 0;
        }
        WM_SIZE => {
            let kind = wparam as u32;
            mark_redraw_needed();
            if kind == SIZE_MINIMIZED {
                push_event(RawInputEvent::WindowMinimizedState(true));
            } else if kind == SIZE_RESTORED || kind == SIZE_MAXIMIZED {
                push_event(RawInputEvent::WindowMinimizedState(false));
            }
        }
        WM_EXITSIZEMOVE | WM_DISPLAYCHANGE | WM_SHOWWINDOW => {
            mark_redraw_needed();
        }
        WM_DPICHANGED => {
            mark_redraw_needed();
            // SAFETY: WM_DPICHANGED supplies lparam pointing to a valid RECT for the duration of the message and
            // suggested is null-checked.
            unsafe {
                let suggested = lparam as *const RECT;
                if !suggested.is_null() {
                    let r = *suggested;
                    let _ = SetWindowPos(
                        hwnd,
                        std::ptr::null_mut(),
                        r.left,
                        r.top,
                        r.right - r.left,
                        r.bottom - r.top,
                        SWP_NOACTIVATE | SWP_NOZORDER,
                    );
                }
            }
            return 0;
        }
        WM_ACTIVATE => {
            let active = (wparam as u32 & 0xffff) != WA_INACTIVE;
            push_event(RawInputEvent::WindowActiveState(active));
        }
        WM_KILLFOCUS => {
            let next_focus = wparam as HWND;
            // SAFETY: next_focus is null-checked and pid points to a valid stack u32 for GetWindowThreadProcessId.
            let same_process = unsafe {
                if next_focus.is_null() {
                    false
                } else {
                    let mut pid = 0u32;
                    GetWindowThreadProcessId(next_focus, &mut pid);
                    pid != 0 && pid == windows_sys::Win32::System::Threading::GetCurrentProcessId()
                }
            };
            if !same_process {
                push_event(RawInputEvent::FocusLost);
            }
            return 0;
        }
        WM_KEYDOWN => {
            let vk = wparam as u16;
            let repeat = (lparam & 0x4000_0000) != 0;
            push_event(RawInputEvent::Key { vk, down: true, repeat });
            return 0;
        }
        WM_KEYUP => {
            let vk = wparam as u16;
            push_event(RawInputEvent::Key {
                vk,
                down: false,
                repeat: false,
            });
            return 0;
        }
        WM_SYSKEYDOWN => {
            let vk = wparam as u16;
            if vk == 0x12 || vk == 0x79 || vk == 0x0d {
                let repeat = (lparam & 0x4000_0000) != 0;
                push_event(RawInputEvent::Key { vk, down: true, repeat });
            }
            // SAFETY: hwnd, msg, wparam, and lparam are the unmodified parameters forwarded by Windows to this window
            // procedure.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        WM_SYSKEYUP => {
            let vk = wparam as u16;
            if vk == 0x12 || vk == 0x79 || vk == 0x0d {
                push_event(RawInputEvent::Key {
                    vk,
                    down: false,
                    repeat: false,
                });
            }
            // SAFETY: hwnd, msg, wparam, and lparam are the unmodified parameters forwarded by Windows to this window
            // procedure.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        WM_CANCELMODE => {
            // SAFETY: hwnd, msg, wparam, and lparam are the unmodified parameters forwarded by Windows to this window
            // procedure. Cancel-mode enters modal UI (menus, dialogs) without losing window focus.
            return unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) };
        }
        WM_CHAR => return 0,
        WM_MOUSEMOVE => {
            if !TRACKING_LEAVE.with(|t| *t.borrow()) {
                // SAFETY: tme is a stack TRACKMOUSEEVENT with cbSize set and TrackMouseEvent does not retain the
                // pointer after returning.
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
            let x = (lparam & 0xffff) as i16 as i32;
            let y = ((lparam >> 16) & 0xffff) as i16 as i32;
            push_event(RawInputEvent::MouseMoved {
                point: ClientPoint {
                    x: f64::from(x),
                    y: f64::from(y),
                },
            });
            return 0;
        }
        WM_LBUTTONDOWN | WM_LBUTTONUP | WM_LBUTTONDBLCLK | WM_RBUTTONDOWN | WM_RBUTTONUP | WM_RBUTTONDBLCLK
        | WM_MBUTTONDOWN | WM_MBUTTONUP | WM_MBUTTONDBLCLK => {
            let x = (lparam & 0xffff) as i16 as i32;
            let y = ((lparam >> 16) & 0xffff) as i16 as i32;
            let Some((button, down)) = mouse_button_for_message(msg) else {
                return 0;
            };
            // SAFETY: SetCapture/ReleaseCapture are called with the valid message-dispatch hwnd from Windows.
            unsafe {
                if down {
                    SetCapture(hwnd);
                } else {
                    let still_down = ((wparam as u32) & (0x0001 | 0x0002 | 0x0010)) != 0;
                    if !still_down {
                        ReleaseCapture();
                    }
                }
            }
            push_event(RawInputEvent::MouseButton {
                button,
                down,
                point: ClientPoint {
                    x: f64::from(x),
                    y: f64::from(y),
                },
            });
            return 0;
        }
        WM_XBUTTONDOWN | WM_XBUTTONUP => {
            let hi = ((wparam >> 16) & 0xffff) as u16;
            let vk = if hi == 2 { 0x06 } else { 0x05 };
            push_event(RawInputEvent::Key {
                vk,
                down: msg == WM_XBUTTONDOWN,
                repeat: false,
            });
            return 1;
        }
        WM_MOUSEWHEEL => {
            let delta = ((wparam >> 16) & 0xffff) as i16 as i32;
            push_event(RawInputEvent::Wheel { delta });
            return 0;
        }
        WM_SETCURSOR => {
            let hit = (lparam & 0xffff) as u16 as u32;
            if hit == HTCLIENT {
                // SAFETY: CUR_HCURSOR stores a valid cursor handle maintained by cursor update methods or system
                // LoadCursorW fallback.
                unsafe {
                    let cur = CUR_HCURSOR.with(|c| *c.borrow()) as HCURSOR;
                    if cur.is_null() {
                        let arrow = LoadCursorW(std::ptr::null_mut(), IDC_ARROW);
                        if !arrow.is_null() {
                            SetCursor(arrow);
                        }
                    } else {
                        SetCursor(cur);
                    }
                }
                return 1;
            }
        }
        WM_ACTIVATEAPP => {
            let active = wparam != 0;
            push_event(RawInputEvent::AppActiveState(active));
            return 0;
        }
        WM_SETFOCUS => {
            // SAFETY: CUR_HCURSOR is only set to non-null HCURSOR handles that remain valid and SetCursor checks for
            // null.
            unsafe {
                CUR_HCURSOR.with(|c| {
                    let cur = *c.borrow() as HCURSOR;
                    if !cur.is_null() {
                        SetCursor(cur);
                    }
                });
            }
            return 0;
        }
        WM_MOUSEACTIVATE => {
            return MA_ACTIVATE as isize;
        }

        _ => {}
    }
    // SAFETY: hwnd, msg, wparam, and lparam are forwarded unchanged to the default window procedure.
    unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
}

fn client_border_size(hwnd: HWND) -> (i32, i32) {
    // SAFETY: hwnd is provided by Windows message dispatch and wr/rc/tl are stack RECT/POINT buffers passed by pointer.
    unsafe {
        let mut wr = std::mem::zeroed::<RECT>();
        if GetWindowRect(hwnd, &mut wr) == 0 {
            return (0, 0);
        }
        let mut rc = std::mem::zeroed::<RECT>();
        if GetClientRect(hwnd, &mut rc) == 0 {
            return (0, 0);
        }
        let mut tl = POINT { x: 0, y: 0 };
        let _ = ClientToScreen(hwnd, &mut tl);
        let bw = (tl.x - wr.left) + (wr.right - tl.x - (rc.right - rc.left));
        let bh = (tl.y - wr.top) + (wr.bottom - tl.y - (rc.bottom - rc.top));
        (bw.max(0), bh.max(0))
    }
}

fn adjust_sizing_rect(hwnd: HWND, edge: u32, r: &mut RECT) {
    // SAFETY: IsZoomed and IsIconic take hwnd from Windows message dispatch and dereference no caller pointers.
    if unsafe { IsZoomed(hwnd) != 0 || IsIconic(hwnd) != 0 } {
        return;
    }
    let (lw, lh) = LOGICAL_ASPECT.with(|a| *a.borrow());
    if lw <= 0 || lh <= 0 {
        return;
    }
    let (fw, fh) = client_border_size(hwnd);
    let cw = (r.right - r.left - fw).max(1);
    let ch = (r.bottom - r.top - fh).max(1);
    let (ncw, nch) = aspect_clamped_client_size(cw, ch, (lw, lh), edge);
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

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {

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

    use super::aspect_clamped_client_size;
    use super::fit_logical_client_size;
    use super::logical_from_physical;
    use super::mouse_button_for_message;
    use super::physical_from_logical;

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
}
