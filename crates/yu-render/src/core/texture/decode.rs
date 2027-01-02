use crate::core::texture::Texture;
use crate::core::texture::is_png;
use crate::core::tuning::RenderTuning;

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

pub fn decode_dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if let Some(size) = yu_format::image::ycg::dimensions(bytes) {
        return Some(size);
    }
    if let Some(size) = yu_format::image::ydg::dimensions(bytes) {
        return Some(size);
    }
    if bytes.len() >= 14 && bytes.starts_with(b"qoif") {
        let width = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
        let height = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
        return (width > 0 && height > 0).then_some((width, height));
    }
    if bytes.len() >= 54 && &bytes[0..2] == b"BM" {
        let width = i32::from_le_bytes([bytes[18], bytes[19], bytes[20], bytes[21]]);
        let height = i32::from_le_bytes([bytes[22], bytes[23], bytes[24], bytes[25]]);
        return (width > 0 && height != 0).then_some((width as u32, height.unsigned_abs()));
    }
    if is_png(bytes) && bytes.len() >= 24 && &bytes[12..16] == b"IHDR" {
        let width = u32::from_be_bytes([bytes[16], bytes[17], bytes[18], bytes[19]]);
        let height = u32::from_be_bytes([bytes[20], bytes[21], bytes[22], bytes[23]]);
        return (width > 0 && height > 0).then_some((width, height));
    }
    let reader = image::ImageReader::new(std::io::Cursor::new(bytes))
        .with_guessed_format()
        .ok()?;
    reader.into_dimensions().ok()
}

pub(super) fn decode_asset_unnormalized(bytes: &[u8], _tuning: RenderTuning) -> Result<Texture, String> {
    if yu_format::image::ycg::is_ycg(bytes) {
        let image = yu_format::image::ycg::decode(bytes).map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
        return Ok(Texture {
            width: image.width,
            height: image.height,
            rgba: image.rgba,
        });
    }

    if yu_format::image::ydg::is_ydg(bytes) {
        let ydg = yu_format::image::ydg::parse(bytes).map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
        let width = u32::from(ydg.width);
        let height = u32::from(ydg.height);
        let mut rgba = vec![0u8; (width * height * 4) as usize];
        let mut y = 0u32;
        for (index, frame) in ydg.frames.iter().enumerate() {
            match frame.codec {
                yu_format::image::ydg::YdgCodec::Qoi => {
                    let dst = &mut rgba[(y * width * 4) as usize..];
                    yu_format::image::ydg::decode_qoi_into(
                        frame.bytes,
                        (ydg.width, frame.height),
                        dst,
                        (width * 4) as usize,
                    )
                    .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
                }

                yu_format::image::ydg::YdgCodec::WebP => {
                    let piece = decode_with_image(frame.bytes).map_err(|e| format!("YDG frame {index} WebP: {e}"))?;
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
                }
                yu_format::image::ydg::YdgCodec::Other(code) => {
                    return Err(format!("YDG frame codec {code} has no decoder wired"));
                }
            }
            y += u32::from(frame.height);
        }
        return Ok(Texture { width, height, rgba });
    }

    if bytes.len() >= 14 && bytes.starts_with(b"qoif") {
        let w = u16::try_from(u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]))
            .map_err(|_| "QOI width exceeds u16".to_string())?;
        let h = u16::try_from(u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]))
            .map_err(|_| "QOI height exceeds u16".to_string())?;
        let image = yu_format::image::ydg::decode_qoi(bytes, (w, h))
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
    if is_png(bytes) {
        return crate::core::png::decode_texture(bytes);
    }
    decode_with_image(bytes)
}

pub fn decode_bmp32_bgra(bytes: &[u8]) -> Option<Result<Texture, String>> {
    if bytes.len() < 54 || &bytes[0..2] != b"BM" {
        return None;
    }
    let u16_at = |off: usize| u16::from_le_bytes([bytes[off], bytes[off + 1]]);
    let u32_at = |off: usize| u32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
    let i32_at = |off: usize| i32::from_le_bytes([bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]);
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
    image::load_from_memory(bytes)
        .map(|img| {
            let img = img.into_rgba8();
            Texture {
                width: img.width(),
                height: img.height(),
                rgba: img.into_raw(),
            }
        })
        .map_err(|e| e.to_string())
}
