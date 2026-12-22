use std::ffi::c_void;

use windows_sys::Win32::Graphics::Gdi::BI_RGB;
use windows_sys::Win32::Graphics::Gdi::BITMAPINFO;
use windows_sys::Win32::Graphics::Gdi::BITMAPINFOHEADER;
use windows_sys::Win32::Graphics::Gdi::CreateBitmap;
use windows_sys::Win32::Graphics::Gdi::CreateDIBSection;
use windows_sys::Win32::Graphics::Gdi::DIB_RGB_COLORS;
use windows_sys::Win32::Graphics::Gdi::DeleteObject;
use windows_sys::Win32::Graphics::Gdi::GetDC;
use windows_sys::Win32::Graphics::Gdi::RGBQUAD;
use windows_sys::Win32::Graphics::Gdi::ReleaseDC;
use windows_sys::Win32::Graphics::Gdi::SetBitmapBits;
use windows_sys::Win32::UI::WindowsAndMessaging::CreateIcon;
use windows_sys::Win32::UI::WindowsAndMessaging::CreateIconIndirect;
use windows_sys::Win32::UI::WindowsAndMessaging::HCURSOR;
use windows_sys::Win32::UI::WindowsAndMessaging::HICON;
use windows_sys::Win32::UI::WindowsAndMessaging::ICONINFO;
use windows_sys::Win32::UI::WindowsAndMessaging::IDC_ARROW;
use windows_sys::Win32::UI::WindowsAndMessaging::LoadCursorW;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum CursorChoice {
    Hidden,
    SystemArrow,
    BuiltinNormal,
    BuiltinClick,
    SystemKind(i64),
    CustomImage,
}

pub fn cursor_choice(
    visible: bool,
    in_client: bool,
    custom: Option<&(u32, u32, Vec<u8>, u32, u32)>,
    kind: i64,
    click_state: bool,
    has_click: bool,
    has_normal: bool,
) -> CursorChoice {
    if !visible && in_client {
        return CursorChoice::Hidden;
    }
    if !in_client {
        return CursorChoice::SystemArrow;
    }
    if custom.is_some() {
        return CursorChoice::CustomImage;
    }
    if kind == 1 {
        return CursorChoice::SystemKind(1);
    }
    if click_state && has_click {
        return CursorChoice::BuiltinClick;
    }
    if has_normal {
        return CursorChoice::BuiltinNormal;
    }
    if click_state {
        return CursorChoice::SystemKind(11);
    }
    CursorChoice::SystemKind(kind)
}

pub fn icon_from_rgba(width: u32, height: u32, rgba: &[u8]) -> HICON {
    let (w, h) = (width.min(64) as usize, height.min(64) as usize);
    icon_rgba_nearest(width, height, rgba, w, h)
}

pub fn scaled_icon_from_rgba(rgba: &[u8], width: u32, height: u32, size: usize) -> HICON {
    icon_rgba_nearest(width, height, rgba, size, size)
}

fn icon_rgba_nearest(width: u32, height: u32, rgba: &[u8], w: usize, h: usize) -> HICON {
    if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize || w == 0 || h == 0 {
        return std::ptr::null_mut();
    }
    let mut xor_bits = vec![0u8; w * h * 4];
    let mask_bytes = w.div_ceil(32) * 4;
    let mut and_bits = vec![0u8; mask_bytes * h];
    for y in 0..h {
        let sy = y * (height as usize) / h;
        for x in 0..w {
            let sx = x * (width as usize) / w;
            let src = (sy * width as usize + sx) * 4;
            let dst = ((h - 1 - y) * w + x) * 4;
            xor_bits[dst] = rgba[src + 2];
            xor_bits[dst + 1] = rgba[src + 1];
            xor_bits[dst + 2] = rgba[src];
            xor_bits[dst + 3] = rgba[src + 3];
            if rgba[src + 3] < 128 {
                let mask_idx = (h - 1 - y) * mask_bytes + x / 8;
                and_bits[mask_idx] |= 0x80 >> (x % 8);
            }
        }
    }
    // SAFETY: and_bits and xor_bits live slices of matching dimensions and CreateIcon copies the pixel data before
    // returning.
    unsafe {
        CreateIcon(
            std::ptr::null_mut(),
            w as i32,
            h as i32,
            1,
            32,
            and_bits.as_ptr(),
            xor_bits.as_ptr(),
        )
    }
}

pub fn arrow_handle() -> HCURSOR {
    // SAFETY: LoadCursorW with null instance and IDC_ARROW loads a predefined system cursor that does not need
    // destruction.
    unsafe { LoadCursorW(std::ptr::null_mut(), IDC_ARROW) }
}

pub fn hash_rgba(rgba: &[u8]) -> u64 {
    let mut h: u64 = 0xcbf29ce484222325;
    for b in rgba.iter().take(65536) {
        h ^= u64::from(*b);
        h = h.wrapping_mul(0x100000001b3);
    }
    h ^ (rgba.len() as u64).rotate_left(17)
}

pub fn scaled_cursor_bilinear(rgba: &[u8], w: u32, h: u32, scale: f64, hx: f64, hy: f64) -> HCURSOR {
    if w == 0 || h == 0 || rgba.len() < (w * h * 4) as usize || scale <= 0.0 {
        return std::ptr::null_mut();
    }
    let out_w = ((f64::from(w) * scale).round() as u32).max(1);
    let out_h = ((f64::from(h) * scale).round() as u32).max(1);
    let mut out = vec![0u8; (out_w * out_h * 4) as usize];
    for y in 0..out_h {
        for x in 0..out_w {
            let sx = ((f64::from(x) + 0.5) / scale - 0.5).max(0.0);
            let sy = ((f64::from(y) + 0.5) / scale - 0.5).max(0.0);
            let x0 = (sx.floor() as u32).min(w - 1);
            let y0 = (sy.floor() as u32).min(h - 1);
            let x1 = (x0 + 1).min(w - 1);
            let y1 = (y0 + 1).min(h - 1);
            let fx = sx - f64::from(x0);
            let fy = sy - f64::from(y0);
            let di = ((y * out_w + x) * 4) as usize;
            for c in 0..4usize {
                let p00 = f64::from(rgba[((y0 * w + x0) * 4) as usize + c]);
                let p10 = f64::from(rgba[((y0 * w + x1) * 4) as usize + c]);
                let p01 = f64::from(rgba[((y1 * w + x0) * 4) as usize + c]);
                let p11 = f64::from(rgba[((y1 * w + x1) * 4) as usize + c]);
                let v = (p00 * (1.0 - fx) + p10 * fx) * (1.0 - fy) + (p01 * (1.0 - fx) + p11 * fx) * fy;
                out[di + c] = v.round().clamp(0.0, 255.0) as u8;
            }
        }
    }
    let hx_out = (hx * scale).round().max(0.0) as u32;
    let hy_out = (hy * scale).round().max(0.0) as u32;
    cursor_from_rgba(out_w, out_h, &out, hx_out.min(out_w - 1), hy_out.min(out_h - 1))
}

pub fn cursor_from_rgba(width: u32, height: u32, rgba: &[u8], hotspot_x: u32, hotspot_y: u32) -> HCURSOR {
    if width == 0 || height == 0 || rgba.len() < (width * height * 4) as usize {
        return std::ptr::null_mut();
    }
    // SAFETY: bmi is initialized with valid header dimensions, bits and hdc out-params point to stack storage, and
    // Win32 calls run sequentially.
    unsafe {
        let bmi = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: std::mem::size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width as i32,
                biHeight: -(height as i32),
                biPlanes: 1,
                biBitCount: 32,
                biCompression: BI_RGB,
                ..std::mem::zeroed()
            },
            bmiColors: [std::mem::zeroed::<RGBQUAD>()],
        };
        let mut bits: *mut c_void = std::ptr::null_mut();
        let hdc = GetDC(std::ptr::null_mut());
        let hbm_color = CreateDIBSection(hdc, &bmi, DIB_RGB_COLORS, &mut bits, std::ptr::null_mut(), 0);
        let hbm_mask = CreateBitmap(width as i32, height as i32, 1, 1, std::ptr::null());
        if hbm_color.is_null() || hbm_mask.is_null() {
            if !hbm_color.is_null() {
                DeleteObject(hbm_color);
            }
            if !hbm_mask.is_null() {
                DeleteObject(hbm_mask);
            }
            ReleaseDC(std::ptr::null_mut(), hdc);
            return std::ptr::null_mut();
        }
        let mut and_mask = vec![0u8; (width as usize).div_ceil(32) * 4 * height as usize];
        if !bits.is_null() {
            let dst = std::slice::from_raw_parts_mut(bits as *mut u8, (width * height * 4) as usize);
            for y in 0..height as usize {
                for x in 0..width as usize {
                    let src = (y * width as usize + x) * 4;
                    let out = (y * width as usize + x) * 4;
                    let a = rgba[src + 3];
                    dst[out] = rgba[src + 2];
                    dst[out + 1] = rgba[src + 1];
                    dst[out + 2] = rgba[src];
                    dst[out + 3] = a;
                    if a < 128 {
                        and_mask[y * (width as usize).div_ceil(32) * 4 + x / 8] |= 0x80 >> (x % 8);
                    }
                }
            }
        }
        SetBitmapBits(hbm_mask, (and_mask.len()) as u32, and_mask.as_ptr() as *const c_void);
        let info = ICONINFO {
            fIcon: 0,
            xHotspot: hotspot_x.min(width.saturating_sub(1)),
            yHotspot: hotspot_y.min(height.saturating_sub(1)),
            hbmMask: hbm_mask,
            hbmColor: hbm_color,
        };
        let hcur = CreateIconIndirect(&info);
        DeleteObject(hbm_color);
        DeleteObject(hbm_mask);
        ReleaseDC(std::ptr::null_mut(), hdc);
        hcur
    }
}

#[cfg(test)]
#[allow(clippy::unwrap_used)]
mod tests {
    use super::CursorChoice;
    use super::cursor_choice;

    fn dummy_custom() -> Option<(u32, u32, Vec<u8>, u32, u32)> {
        Some((32, 32, vec![255; 32 * 32 * 4], 0, 0))
    }

    #[test]
    fn builtin_normal_and_click_switch_and_hand_hover_works() {
        assert_eq!(
            cursor_choice(true, true, None, 0, false, true, true),
            CursorChoice::BuiltinNormal
        );
        assert_eq!(
            cursor_choice(true, true, None, 0, true, true, true),
            CursorChoice::BuiltinClick
        );
        assert_ne!(
            cursor_choice(true, true, None, 0, false, true, true),
            cursor_choice(true, true, None, 0, true, true, true),
            "normal and click cursors must map to distinct choices so SetCursor is called on transition"
        );
    }

    #[test]
    fn ibeam_takes_precedence_over_hand_hover_without_custom() {
        assert_eq!(
            cursor_choice(true, true, None, 1, true, true, true),
            CursorChoice::SystemKind(1)
        );
        assert_eq!(
            cursor_choice(true, true, None, 1, false, true, true),
            CursorChoice::SystemKind(1)
        );
    }

    #[test]
    fn outside_client_or_inactive_app_restores_system_arrow_and_never_hides() {
        assert_eq!(
            cursor_choice(false, false, None, 11, true, true, true),
            CursorChoice::SystemArrow
        );
        assert_eq!(
            cursor_choice(true, false, None, 11, true, true, true),
            CursorChoice::SystemArrow
        );
        assert_eq!(
            cursor_choice(false, true, None, 0, false, true, true),
            CursorChoice::Hidden
        );
    }

    #[test]
    fn custom_script_cursor_overrides_builtin_pointer() {
        assert_eq!(
            cursor_choice(true, true, dummy_custom().as_ref(), 11, true, true, true),
            CursorChoice::CustomImage
        );
        assert_eq!(
            cursor_choice(true, true, None, 11, false, true, true),
            CursorChoice::BuiltinNormal
        );
    }
}
