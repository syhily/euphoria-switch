use yu_format::Codec as TextCodec;

use crate::identity::IconImage;
use crate::identity::icon::read_i32;
use crate::identity::icon::read_u16;
use crate::identity::icon::read_u32;
pub(super) fn decode_title(bytes: &[u8]) -> Option<String> {
    if bytes.is_empty() {
        return None;
    }
    let text = TextCodec::Cp932.decode(bytes, b"ysbin/yscfg.ybn").ok()?;
    let trimmed = text.trim_matches(|c: char| c == '\0' || c.is_whitespace()).to_string();
    if trimmed.is_empty() { None } else { Some(trimmed) }
}

pub(super) fn decode_dib_icon(bytes: &[u8]) -> Option<IconImage> {
    const PNG_SIGNATURE: &[u8] = b"\x89PNG\r\n\x1a\n";
    if bytes.starts_with(PNG_SIGNATURE) {
        return None;
    }
    let header_size = read_u32(bytes, 0)? as usize;
    let width = read_i32(bytes, 4)?;
    let height_raw = read_i32(bytes, 8)?;
    let bpp = read_u16(bytes, 14)?;
    let compression = read_u32(bytes, 16)?;
    if header_size < 40 || compression != 0 || width <= 0 || height_raw == 0 {
        return None;
    }
    let width = width as usize;
    let full_height = height_raw.unsigned_abs() as usize;
    if full_height % 2 != 0 {
        return None;
    }
    let height = full_height / 2;
    if width == 0 || height == 0 || width > 512 || height > 512 {
        return None;
    }
    if !matches!(bpp, 8 | 24 | 32) {
        return None;
    }
    let top_down = height_raw < 0;

    let mut pixel_offset = header_size;
    let palette: Vec<[u8; 4]> = if bpp == 8 {
        let used = read_u32(bytes, 32)? as usize;
        let count = if used == 0 { 256 } else { used.min(256) };
        let end = pixel_offset.checked_add(count.checked_mul(4)?)?;
        if end > bytes.len() {
            return None;
        }
        let mut out = Vec::with_capacity(count);
        for index in 0..count {
            let at = pixel_offset + index * 4;
            out.push([bytes[at + 2], bytes[at + 1], bytes[at], 255]);
        }
        pixel_offset = end;
        out
    } else {
        Vec::new()
    };

    let stride = ((width * usize::from(bpp) + 31) / 32) * 4;
    let pixel_end = pixel_offset.checked_add(stride.checked_mul(height)?)?;
    if pixel_end > bytes.len() {
        return None;
    }

    let mut rgba = vec![0u8; width * height * 4];
    let mut any_alpha = false;
    for y in 0..height {
        let source_y = if top_down { y } else { height - 1 - y };
        let row = pixel_offset + source_y * stride;
        for x in 0..width {
            let (r, g, b, a) = match bpp {
                32 => {
                    let at = row + x * 4;
                    (bytes[at + 2], bytes[at + 1], bytes[at], bytes[at + 3])
                }
                24 => {
                    let at = row + x * 3;
                    (bytes[at + 2], bytes[at + 1], bytes[at], 255)
                }
                _ => {
                    let at = row + x;
                    let entry = *palette.get(usize::from(bytes[at]))?;
                    (entry[0], entry[1], entry[2], entry[3])
                }
            };
            if a != 0 {
                any_alpha = true;
            }
            let at = (y * width + x) * 4;
            rgba[at] = r;
            rgba[at + 1] = g;
            rgba[at + 2] = b;
            rgba[at + 3] = a;
        }
    }

    if bpp == 32 && !any_alpha {
        for alpha in rgba.iter_mut().skip(3).step_by(4) {
            *alpha = 255;
        }
    }

    let needs_mask = bpp != 32 || !any_alpha;
    if needs_mask {
        let mask_offset = pixel_end;
        let mask_stride = ((width + 31) / 32) * 4;
        if let Some(mask_end) = mask_offset.checked_add(mask_stride.checked_mul(height)?) {
            if mask_end <= bytes.len() {
                for y in 0..height {
                    let source_y = if top_down { y } else { height - 1 - y };
                    let row = mask_offset + source_y * mask_stride;
                    for x in 0..width {
                        if bytes[row + x / 8] & (0x80 >> (x % 8)) != 0 {
                            rgba[(y * width + x) * 4 + 3] = 0;
                        }
                    }
                }
            }
        }
    }

    Some(IconImage {
        width: width as u32,
        height: height as u32,
        rgba,
    })
}
