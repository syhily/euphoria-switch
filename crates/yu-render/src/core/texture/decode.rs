use super::*;

pub fn decode_asset(bytes: &[u8], tuning: RenderTuning) -> Result<Texture, String> {
    decode_asset_unnormalized(bytes, tuning).map(|mut texture| {
        for pixel in texture.rgba.chunks_exact_mut(4) {
            if pixel[3] == 0 {
                pixel[..3].copy_from_slice(&[128; 3]);
            }
        }
        texture
    })
}

pub(super) fn decode_asset_unnormalized(
    bytes: &[u8],
    _tuning: RenderTuning,
) -> Result<Texture, String> {
    if yu_format::ycg::is_ycg(bytes) {
        let image = yu_format::ycg::decode(bytes)
            .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
        return Ok(Texture {
            width: image.width,
            height: image.height,
            rgba: image.rgba,
        });
    }

    if yu_format::ydg::is_ydg(bytes) {
        let ydg = yu_format::ydg::parse(bytes)
            .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
        let width = u32::from(ydg.width);
        let height = u32::from(ydg.height);
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        let mut y = 0u32;
        for (index, frame) in ydg.frames.iter().enumerate() {
            let piece = match frame.codec {
                yu_format::ydg::YdgCodec::Qoi => {
                    let image = yu_format::ydg::decode_qoi(frame.bytes, (ydg.width, frame.height))
                        .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
                    Texture {
                        width: image.width,
                        height: image.height,
                        rgba: image.rgba,
                    }
                }

                yu_format::ydg::YdgCodec::WebP => decode_with_image(frame.bytes)
                    .map_err(|e| format!("YDG frame {index} WebP: {e}"))?,
                yu_format::ydg::YdgCodec::Other(code) => {
                    return Err(format!("YDG frame codec {code} has no decoder wired"));
                }
            };
            if piece.width != width || piece.height != u32::from(frame.height) {
                return Err(format!(
                    "YDG frame {index} size {}x{} disagrees with the frame table {}x{}",
                    piece.width, piece.height, width, frame.height
                ));
            }
            let copy_h = piece.height.min(height.saturating_sub(y));
            if copy_h > 0 {
                let dst = &mut rgba[(y * width * 4) as usize..((y + copy_h) * width * 4) as usize];
                let src = &piece.rgba[..(copy_h * width * 4) as usize];
                dst.copy_from_slice(src);
            }
            y += piece.height;
        }
        return Ok(Texture {
            width,
            height,
            rgba,
        });
    }

    if bytes.len() >= 14 && bytes.starts_with(b"qoif") {
        let w = u16::try_from(u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]))
            .map_err(|_| "QOI width exceeds u16".to_string())?;
        let h = u16::try_from(u32::from_be_bytes([
            bytes[8], bytes[9], bytes[10], bytes[11],
        ]))
        .map_err(|_| "QOI height exceeds u16".to_string())?;
        let image = yu_format::ydg::decode_qoi(bytes, (w, h))
            .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
        return Ok(Texture {
            width: image.width,
            height: image.height,
            rgba: image.rgba,
        });
    }

    if let Some(result) = decode_bmp32_bgra(bytes) {
        return result;
    }
    #[cfg(any(target_os = "android", target_os = "horizon"))]
    if is_png(bytes) && _tuning.png_backend == PngBackend::Libpng {
        let started = std::time::Instant::now();
        let fast = crate::core::png_libpng::decode_texture(bytes);
        let fast_us = started.elapsed().as_micros();

        if _tuning.png_cmp {
            let t2 = std::time::Instant::now();
            let slow = decode_with_image(bytes);
            let slow_us = t2.elapsed().as_micros();
            match (&fast, &slow) {
                (Ok(a), Ok(b)) => log::warn!(
                    target: "yu-kernel",
                    "[pngcmp] {}x{} libpng={}us image={}us ratio={:.2}x same={}",
                    a.width,
                    a.height,
                    fast_us,
                    slow_us,
                    slow_us as f64 / fast_us.max(1) as f64,
                    a.width == b.width && a.height == b.height && a.rgba == b.rgba
                ),
                _ => log::warn!(
                    target: "yu-kernel",
                    "[pngcmp] libpng={}us(ok={}) image={}us(ok={})",
                    fast_us,
                    fast.is_ok(),
                    slow_us,
                    slow.is_ok()
                ),
            }
        }
        return fast.or_else(|_| decode_with_image(bytes));
    }
    decode_with_image(bytes)
}

pub fn decode_bmp32_bgra(bytes: &[u8]) -> Option<Result<Texture, String>> {
    if bytes.len() < 54 || &bytes[0..2] != b"BM" {
        return None;
    }
    let u16_at = |off: usize| u16::from_le_bytes([bytes[off], bytes[off + 1]]);
    let u32_at = |off: usize| {
        u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    };
    let i32_at = |off: usize| {
        i32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]])
    };
    let data_off = u32_at(10) as usize;
    let dib = u32_at(14);
    if dib < 40 {
        return None;
    }
    let width = i32_at(18);
    let height = i32_at(22);
    let bpp = u16_at(28);
    let compression = u32_at(30);
    if width <= 0 || height == 0 || bpp != 32 || compression != 0 {
        return None;
    }
    let w = width as usize;
    let h = height.unsigned_abs() as usize;
    let stride = w.saturating_mul(4);
    let Some(end) = data_off.checked_add(stride.saturating_mul(h)) else {
        return Some(Err("BMP32 pixel region offset overflow".to_string()));
    };
    if end > bytes.len() {
        return Some(Err(format!(
            "BMP32 pixel region truncated: need {end}, got {}",
            bytes.len()
        )));
    }
    let top_down = height < 0;
    let mut rgba = vec![0u8; w.saturating_mul(h).saturating_mul(4)];
    let mut any_alpha = false;
    for y in 0..h {
        let src_y = if top_down { y } else { h - 1 - y };
        let row = &bytes[data_off + src_y * stride..data_off + (src_y + 1) * stride];
        let dst = &mut rgba[y * stride..(y + 1) * stride];
        for x in 0..w {
            let b = row[x * 4];
            let g = row[x * 4 + 1];
            let r = row[x * 4 + 2];
            let a = row[x * 4 + 3];
            any_alpha |= a != 0;
            dst[x * 4] = r;
            dst[x * 4 + 1] = g;
            dst[x * 4 + 2] = b;
            dst[x * 4 + 3] = a;
        }
    }
    if !any_alpha {
        for px in rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
    }
    Some(Ok(Texture {
        width: w as u32,
        height: h as u32,
        rgba,
    }))
}

pub(super) fn decode_with_image(bytes: &[u8]) -> Result<Texture, String> {
    #[cfg(target_os = "android")]
    let started = std::time::Instant::now();
    let out = image::load_from_memory(bytes)
        .map(|img| {
            let img = img.into_rgba8();
            Texture {
                width: img.width(),
                height: img.height(),
                rgba: img.into_raw(),
            }
        })
        .map_err(|e| e.to_string());
    #[cfg(target_os = "android")]
    {
        let us = started.elapsed().as_micros();
        match &out {
            Ok(t) => log::warn!(
                target: "yu-kernel",
                "[png] image {}x{} {}us",
                t.width,
                t.height,
                us
            ),
            Err(e) => log::warn!(target: "yu-kernel", "[png] image failed {}us: {e}", us),
        }
    }
    out
}
