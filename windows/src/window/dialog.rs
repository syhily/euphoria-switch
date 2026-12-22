use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::SetFocus;
use windows_sys::Win32::UI::WindowsAndMessaging::IDCANCEL;
use windows_sys::Win32::UI::WindowsAndMessaging::IDNO;
use windows_sys::Win32::UI::WindowsAndMessaging::IDOK;
use windows_sys::Win32::UI::WindowsAndMessaging::IDYES;
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindow;
use windows_sys::Win32::UI::WindowsAndMessaging::IsWindowVisible;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_APPLMODAL;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONERROR;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONINFORMATION;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONQUESTION;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_ICONWARNING;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_OK;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_OKCANCEL;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_SETFOREGROUND;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_TOPMOST;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_YESNO;
use windows_sys::Win32::UI::WindowsAndMessaging::MB_YESNOCANCEL;
use windows_sys::Win32::UI::WindowsAndMessaging::MessageBoxW;
use windows_sys::Win32::UI::WindowsAndMessaging::SetForegroundWindow;
use yu_vm::dialog::DialogButtons;
use yu_vm::dialog::DialogIcon;
use yu_vm::dialog::DialogRequest;

use crate::input_dialog::run_input_dialog;
use crate::window::DialogAnswer;
use crate::window::WinWindow;
use crate::window::wide;

impl WinWindow {
    pub fn present_dialog_with_tunnel(
        &self,
        request: &DialogRequest,
        tunnel: Option<&yu_format::text::TunnelTable>,
    ) -> DialogAnswer {
        let texts = yu_host::dialog::decode_dialog_texts(
            request.codec,
            tunnel,
            &request.caption,
            &request.text,
            &request.default_input,
        );
        let caption = texts.caption;
        let text = texts.text;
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
            let extra = if hidden {
                MB_TOPMOST | MB_SETFOREGROUND
            } else {
                MB_APPLMODAL
            };
            // SAFETY: wide() temporary NUL-terminated buffers outlive the synchronous MessageBoxW call and parent is
            // either null or self.hwnd.
            let res = unsafe { MessageBoxW(parent, wide(&text).as_ptr(), wide(&caption).as_ptr(), flags | extra) };
            let button = match res {
                IDOK | IDYES => 1,
                IDCANCEL if request.buttons != DialogButtons::Ok => request.buttons.count(),
                IDNO => 2,
                _ => request.default_button.max(1).min(request.buttons.count()),
            };
            // SAFETY: self.hwnd is checked with IsWindow before EnableWindow/SetForegroundWindow/SetFocus are called on
            // it.
            unsafe {
                if !hidden && IsWindow(self.hwnd) != 0 && IsWindowVisible(self.hwnd) != 0 {
                    EnableWindow(self.hwnd, 1);
                    let _ = SetForegroundWindow(self.hwnd);
                    SetFocus(self.hwnd);
                }
            }
            return DialogAnswer { button, text: None };
        }

        let default_text = texts.default_input;
        // SAFETY: `self.hwnd` is a live top-level window handle owned by this `WinWindow`.
        let (button, text) =
            unsafe { run_input_dialog(self.hwnd, &caption, &text, &default_text, request.input_limit) };
        DialogAnswer { button, text }
    }
}
