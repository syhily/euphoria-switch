use std::cell::RefCell;

use windows_sys::Win32::Foundation::HWND;
use windows_sys::Win32::Foundation::LPARAM;
use windows_sys::Win32::Foundation::LRESULT;
use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Foundation::WPARAM;
use windows_sys::Win32::Graphics::Gdi::COLOR_3DFACE;
use windows_sys::Win32::Graphics::Gdi::GetSysColorBrush;
use windows_sys::Win32::Graphics::Gdi::UpdateWindow;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::SS_LEFT;
use windows_sys::Win32::UI::Controls::EM_SETLIMITTEXT;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::BS_DEFPUSHBUTTON;
use windows_sys::Win32::UI::WindowsAndMessaging::BS_PUSHBUTTON;
use windows_sys::Win32::UI::WindowsAndMessaging::CS_HREDRAW;
use windows_sys::Win32::UI::WindowsAndMessaging::CS_VREDRAW;
use windows_sys::Win32::UI::WindowsAndMessaging::CreateWindowExW;
use windows_sys::Win32::UI::WindowsAndMessaging::DefWindowProcW;
use windows_sys::Win32::UI::WindowsAndMessaging::DestroyWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::DispatchMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::ES_AUTOHSCROLL;
use windows_sys::Win32::UI::WindowsAndMessaging::GetDlgItem;
use windows_sys::Win32::UI::WindowsAndMessaging::GetMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows_sys::Win32::UI::WindowsAndMessaging::GetWindowTextW;
use windows_sys::Win32::UI::WindowsAndMessaging::HMENU;
use windows_sys::Win32::UI::WindowsAndMessaging::HWND_TOP;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_ARROW;
use windows_sys::Win32::UI::WindowsAndMessaging::IDCANCEL;
use windows_sys::Win32::UI::WindowsAndMessaging::IDI_APPLICATION;
use windows_sys::Win32::UI::WindowsAndMessaging::IsDialogMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::LoadCursorW;
use windows_sys::Win32::UI::WindowsAndMessaging::LoadIconW;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_OK;
use windows_sys::Win32::UI::WindowsAndMessaging::MSG;
use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;
use windows_sys::Win32::UI::WindowsAndMessaging::RegisterClassW;
use windows_sys::Win32::UI::WindowsAndMessaging::SW_SHOW;
use windows_sys::Win32::UI::WindowsAndMessaging::SWP_NOSIZE;
use windows_sys::Win32::UI::WindowsAndMessaging::SendMessageW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::SetWindowPos;
use windows_sys::Win32::UI::WindowsAndMessaging::ShowWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::TranslateMessage;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_CLOSE;
use windows_sys::Win32::UI::WindowsAndMessaging::WM_COMMAND;
use windows_sys::Win32::UI::WindowsAndMessaging::WNDCLASSW;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_CAPTION;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_CHILD;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_CLIENTEDGE;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_EX_DLGMODALFRAME;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_POPUP;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_SYSMENU;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_TABSTOP;
use windows_sys::Win32::UI::WindowsAndMessaging::WS_VISIBLE;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(std::iter::once(0)).collect()
}

/// # Safety
///
/// `parent` must be a valid live Win32 window handle for the duration of this modal dialog call.
pub unsafe fn run_input_dialog(
    parent: HWND,
    caption: &str,
    prompt: &str,
    initial: &str,
    limit: u32,
) -> (u8, Option<String>) {
    const EDIT_ID: i32 = 1001;
    const BTN_OK: i32 = 1002;
    const BTN_CANCEL: i32 = 1003;

    thread_local! {
        static FINISHED: RefCell<Option<(u8, Option<String>)>> = const { RefCell::new(None) };
    }

    unsafe extern "system" fn dlg_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        // SAFETY: dlg_proc is a Win32 window procedure receiving valid hwnd and buffer pointers during GetWindowTextW
        // for this dialog lifetime.
        unsafe {
            match msg {
                WM_COMMAND => {
                    let id = (wparam & 0xffff) as i32;
                    if id == BTN_OK {
                        let edit = GetDlgItem(hwnd, EDIT_ID);
                        let mut buf = vec![0u16; 1024];
                        let n = GetWindowTextW(edit, buf.as_mut_ptr(), buf.len() as i32).max(0) as usize;
                        FINISHED.with(|f| *f.borrow_mut() = Some((1, Some(String::from_utf16_lossy(&buf[..n])))));
                        let _ = DestroyWindow(hwnd);
                        return 1;
                    } else if id == BTN_CANCEL || id == IDCANCEL {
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
        // SAFETY: hwnd is the window handle passed by Windows to this window procedure, valid for DefWindowProcW.
        unsafe { DefWindowProcW(hwnd, msg, wparam, lparam) }
    }

    // SAFETY: parent is a caller-provided live HWND; child windows and strings are created with valid null-terminated
    // buffers and destroyed before return.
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
            let _ = MessageBoxW(
                parent,
                wide(&format!("{prompt}\n{initial}")).as_ptr(),
                wide(caption).as_ptr(),
                MB_OK,
            );
            return (1, Some(initial.to_string()));
        }
        EnableWindow(parent, 0);

        CreateWindowExW(
            0,
            wide("STATIC").as_ptr(),
            wide(prompt).as_ptr(),
            WS_CHILD | WS_VISIBLE | SS_LEFT,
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
