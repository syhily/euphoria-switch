#[cfg(target_os = "android")]
mod imp {
    use std::ffi::{c_char, c_int, CStr};

    use libpng_sys::ffi;

    struct ErrBuf {
        text: [u8; 256],
        len: usize,
    }

    impl ErrBuf {
        fn new() -> Self {
            Self {
                text: [0; 256],
                len: 0,
            }
        }
    }

    unsafe extern "C" fn on_error(_png: *mut ffi::png_struct_def, msg: *const c_char) {
        let ctx = unsafe { ffi::png_get_error_ptr(&*_png) }.cast::<ErrBuf>();
        if ctx.is_null() {
            return;
        }
        let ctx = unsafe { &mut *ctx };
        if msg.is_null() {
            return;
        }
        let text = unsafe { CStr::from_ptr(msg) }.to_bytes();
        let n = text.len().min(ctx.text.len());
        ctx.text[..n].copy_from_slice(&text[..n]);
        ctx.len = n;
    }

    unsafe extern "C" fn on_warning(_png: *mut ffi::png_struct_def, _msg: *const c_char) {}

    struct Reader<'a> {
        bytes: &'a [u8],
        pos: usize,
    }

    unsafe extern "C" fn read_data(png: *mut ffi::png_struct_def, out: *mut u8, len: usize) {
        let ctx = unsafe { ffi::png_get_io_ptr(&*png) }.cast::<Reader<'_>>();
        if ctx.is_null() {
            return;
        }
        let ctx = unsafe { &mut *ctx };
        if ctx.pos + len > ctx.bytes.len() {
            unsafe {
                ffi::png_error(&mut *png, c"read out of bounds".as_ptr());
            }
            return;
        }
        unsafe {
            std::ptr::copy_nonoverlapping(ctx.bytes.as_ptr().add(ctx.pos), out, len);
        }
        ctx.pos += len;
    }

    pub fn decode(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
        let mut err = ErrBuf::new();
        let mut reader = Reader { bytes, pos: 0 };

        unsafe {
            let png_ptr = ffi::png_create_read_struct(
                ffi::PNG_LIBPNG_VER_STRING.cast(),
                (&mut err as *mut ErrBuf).cast(),
                Some(on_error),
                Some(on_warning),
            );
            if png_ptr.is_null() {
                return Err("png_create_read_struct failed".to_string());
            }
            let info_ptr = ffi::png_create_info_struct(&*png_ptr);
            if info_ptr.is_null() {
                ffi::png_destroy_read_struct(
                    &mut (png_ptr as *mut _),
                    std::ptr::null_mut(),
                    std::ptr::null_mut(),
                );
                return Err("png_create_info_struct failed".to_string());
            }

            ffi::png_set_read_fn(
                &mut *png_ptr,
                (&mut reader as *mut Reader<'_>).cast(),
                Some(read_data),
            );

            let transforms = (ffi::PNG_TRANSFORM_EXPAND
                | ffi::PNG_TRANSFORM_STRIP_16
                | ffi::PNG_TRANSFORM_GRAY_TO_RGB
                | ffi::PNG_TRANSFORM_PACKING) as c_int;
            ffi::png_read_png(
                &mut *png_ptr,
                &mut *info_ptr,
                transforms,
                std::ptr::null_mut(),
            );

            let width = ffi::png_get_image_width(&*png_ptr, &*info_ptr);
            let height = ffi::png_get_image_height(&*png_ptr, &*info_ptr);
            let channels = ffi::png_get_channels(&*png_ptr, &*info_ptr);
            let rowbytes = ffi::png_get_rowbytes(&*png_ptr, &*info_ptr);

            let mut result: Result<(u32, u32, Vec<u8>), String> =
                Err("not initialized".to_string());
            if width == 0 || height == 0 {
                result = Err("size is 0".to_string());
            } else if rowbytes == 0 || rowbytes < width as usize * channels as usize {
                result = Err(format!("abnormal row width: rowbytes={rowbytes}"));
            } else {
                let mut rgba = Vec::with_capacity(width as usize * height as usize * 4);
                let rows = ffi::png_get_rows(&*png_ptr, &mut *info_ptr);
                if rows.is_null() {
                    result = Err("png_get_rows returned null".to_string());
                } else {
                    for y in 0..height as usize {
                        let row = *rows.add(y);
                        if row.is_null() {
                            result = Err(format!("row {y} is null"));
                            break;
                        }
                        let src = std::slice::from_raw_parts(row, rowbytes);
                        match channels {
                            4 => rgba.extend_from_slice(src),
                            3 => {
                                for px in src.chunks_exact(3) {
                                    rgba.extend_from_slice(px);
                                    rgba.push(255);
                                }
                            }
                            1 => {
                                for &g in src {
                                    rgba.extend_from_slice(&[g, g, g, 255]);
                                }
                            }
                            2 => {
                                for px in src.chunks_exact(2) {
                                    rgba.extend_from_slice(&[px[0], px[0], px[0], px[1]]);
                                }
                            }
                            n => {
                                result = Err(format!("{n} channels are not supported"));
                                break;
                            }
                        }
                    }
                    if matches!(result, Err(ref e) if e == "not initialized") {
                        result = Ok((width, height, rgba));
                    }
                }
            }

            ffi::png_destroy_read_struct(
                &mut (png_ptr as *mut _),
                &mut (info_ptr as *mut _),
                std::ptr::null_mut(),
            );
            result
        }
    }
}

#[cfg(target_os = "horizon")]
mod imp {
    use std::ffi::{c_int, c_void};

    type AllocFn = unsafe extern "C" fn(*mut c_void, usize) -> *mut u8;

    unsafe extern "C" {
        fn yu_libpng_decode_rgba(
            bytes: *const u8,
            len: usize,
            alloc_fn: AllocFn,
            alloc_ctx: *mut c_void,
            out_w: *mut u32,
            out_h: *mut u32,
        ) -> c_int;
    }

    unsafe extern "C" fn alloc_rgba(ctx: *mut c_void, len: usize) -> *mut u8 {
        let buf = unsafe { &mut *ctx.cast::<Vec<u8>>() };
        buf.clear();
        if buf.try_reserve_exact(len).is_err() {
            return std::ptr::null_mut();
        }
        buf.resize(len, 0);
        buf.as_mut_ptr()
    }

    pub fn decode(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
        let mut rgba = Vec::new();
        let mut width = 0u32;
        let mut height = 0u32;
        let rc = unsafe {
            yu_libpng_decode_rgba(
                bytes.as_ptr(),
                bytes.len(),
                alloc_rgba,
                (&mut rgba as *mut Vec<u8>).cast(),
                &mut width,
                &mut height,
            )
        };
        if rc != 0 {
            return Err(format!("libpng decode failed: {rc}"));
        }
        Ok((width, height, rgba))
    }
}

use crate::core::texture::Texture;

pub fn decode(bytes: &[u8]) -> Result<(u32, u32, Vec<u8>), String> {
    imp::decode(bytes)
}

pub fn decode_texture(bytes: &[u8]) -> Result<Texture, String> {
    let (width, height, rgba) = decode(bytes)?;
    Ok(Texture {
        width,
        height,
        rgba,
    })
}
