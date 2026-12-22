use windows_sys::Win32::Foundation::RECT;
use windows_sys::Win32::Graphics::Gdi::BI_RGB;
use windows_sys::Win32::Graphics::Gdi::BITMAPINFO;
use windows_sys::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows_sys::Win32::Graphics::Gdi::BLACKNESS;
use windows_sys::Win32::Graphics::Gdi::DIB_RGB_COLORS;
use windows_sys::Win32::Graphics::Gdi::GetDC;
use windows_sys::Win32::Graphics::Gdi::HALFTONE;
use windows_sys::Win32::Graphics::Gdi::PatBlt;
use windows_sys::Win32::Graphics::Gdi::ReleaseDC;
use windows_sys::Win32::Graphics::Gdi::SRCCOPY;
use windows_sys::Win32::Graphics::Gdi::SetStretchBltMode;
use windows_sys::Win32::Graphics::Gdi::StretchDIBits;
use windows_sys::Win32::UI::WindowsAndMessaging::GetClientRect;

pub struct GdiPresenter;

impl GdiPresenter {
    pub fn new(_hwnd: *mut core::ffi::c_void) -> Result<Self, String> {
        Ok(Self)
    }

    pub fn present(&mut self, hwnd: *mut core::ffi::c_void, rgba: &[u8], src_w: u32, src_h: u32) {
        if src_w == 0 || src_h == 0 || rgba.len() < (src_w * src_h * 4) as usize {
            return;
        }
        // SAFETY: hwnd is a valid window handle supplied by WinWindow and rect/dc local buffers live across each GDI
        // call.
        unsafe {
            let mut rect = std::mem::zeroed::<RECT>();
            if GetClientRect(hwnd as *mut _, &mut rect) == 0 {
                return;
            }
            let cw = (rect.right - rect.left).max(1);
            let ch = (rect.bottom - rect.top).max(1);
            let vp =
                yu_host::viewport::fit_viewport_rect(f64::from(cw), f64::from(ch), f64::from(src_w), f64::from(src_h));
            let dc = GetDC(hwnd as *mut _);
            if dc.is_null() {
                return;
            }
            PatBlt(dc, 0, 0, cw, ch, BLACKNESS);
            SetStretchBltMode(dc, HALFTONE);
            let mut bgra = Vec::with_capacity(rgba.len());
            for px in rgba[..(src_w * src_h * 4) as usize].chunks_exact(4) {
                bgra.extend_from_slice(&[px[2], px[1], px[0], 255]);
            }
            let bmi = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: src_w as i32,
                    biHeight: -(src_h as i32),
                    biPlanes: 1,
                    biBitCount: 32,
                    biCompression: BI_RGB,
                    ..std::mem::zeroed()
                },
                ..std::mem::zeroed()
            };
            StretchDIBits(
                dc,
                vp.x as i32,
                vp.y as i32,
                vp.width as i32,
                vp.height as i32,
                0,
                0,
                src_w as i32,
                src_h as i32,
                bgra.as_ptr() as *const core::ffi::c_void,
                &bmi,
                DIB_RGB_COLORS,
                SRCCOPY,
            );
            ReleaseDC(hwnd as *mut _, dc);
        }
    }
}
