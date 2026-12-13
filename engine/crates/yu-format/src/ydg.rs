use yu_log::{Boundary, Diag};

use crate::code;

pub const MAGIC: [u8; 12] = *b"YDG\0YU-RIS\0\0";

const FRAME_TABLE: usize = 0x34;

pub const MAX_FRAMES: usize = 16;

pub const MAX_DIM: u16 = 0x2000;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YdgCodec {
    Qoi,

    WebP,

    Other(u8),
}

impl YdgCodec {
    #[must_use]
    pub fn from_code(code: u8) -> Self {
        match code {
            0 => Self::Qoi,
            2 => Self::WebP,
            other => Self::Other(other),
        }
    }
}

#[derive(Clone, Copy, Debug)]
pub struct YdgFrame<'a> {
    pub codec: YdgCodec,
    pub height: u16,

    pub bytes: &'a [u8],
}

#[derive(Clone, Debug)]
pub struct Ydg<'a> {
    pub width: u16,

    pub height: u16,
    pub frames: Vec<YdgFrame<'a>>,
}

#[must_use]
pub fn is_ydg(bytes: &[u8]) -> bool {
    bytes.len() >= FRAME_TABLE && bytes.starts_with(&MAGIC)
}

fn malformed(detail: impl Into<String>) -> Diag {
    Diag::fatal(code::MAGIC, Boundary::Format).with_detail(detail.into())
}

fn broken(code: &'static str, detail: impl Into<String>) -> Diag {
    Diag::fatal(code, Boundary::Format).with_detail(detail.into())
}

pub fn parse(bytes: &[u8]) -> Result<Ydg<'_>, Diag> {
    if !is_ydg(bytes) {
        return Err(malformed("YDG magic mismatch"));
    }
    let u16_at = |off: usize| -> Result<u16, Diag> {
        let pair = bytes
            .get(off..off + 2)
            .ok_or_else(|| broken(code::TRUNCATED, format!("YDG header truncated at {off:#x}")))?;
        Ok(u16::from_le_bytes([pair[0], pair[1]]))
    };
    let u32_at = |off: usize| -> Result<u32, Diag> {
        let quad = bytes
            .get(off..off + 4)
            .ok_or_else(|| broken(code::TRUNCATED, format!("YDG header truncated at {off:#x}")))?;
        Ok(u32::from_le_bytes([quad[0], quad[1], quad[2], quad[3]]))
    };
    let width = u16_at(0x20)?;
    let height = u16_at(0x22)?;
    if width == 0 || height == 0 || width > MAX_DIM || height > MAX_DIM {
        return Err(broken(
            code::LIMIT,
            format!("invalid YDG canvas: {width}x{height}"),
        ));
    }
    let file_size = u32_at(0x14)? as usize;
    if file_size > bytes.len() {
        return Err(broken(
            code::COUNT,
            format!(
                "YDG header declares {file_size} bytes, file has {}",
                bytes.len()
            ),
        ));
    }
    let count = u32_at(0x30)? as usize;
    if count == 0 || count > MAX_FRAMES {
        return Err(broken(
            code::LIMIT,
            format!("invalid YDG frame count: {count}"),
        ));
    }
    let mut frames = Vec::with_capacity(count);
    let mut total_height = 0u32;
    for index in 0..count {
        let base = FRAME_TABLE + index * 16;
        let offset = u32_at(base)? as usize;
        let len = u32_at(base + 4)? as usize;
        let codec = YdgCodec::from_code(bytes[base + 8]);
        let frame_h = u16_at(base + 0x0a)?;
        if frame_h == 0 {
            return Err(broken(
                code::LIMIT,
                format!("YDG frame {index} has height 0"),
            ));
        }
        let end = offset
            .checked_add(len)
            .ok_or_else(|| broken(code::LIMIT, format!("YDG frame {index} length overflow")))?;
        if end > bytes.len() {
            return Err(broken(
                code::COUNT,
                format!(
                    "YDG frame {index} crosses EOF: {offset:#x}+{len:#x} > {}",
                    bytes.len()
                ),
            ));
        }
        total_height = total_height.saturating_add(u32::from(frame_h));
        frames.push(YdgFrame {
            codec,
            height: frame_h,
            bytes: &bytes[offset..end],
        });
    }
    if total_height != u32::from(height) {
        return Err(broken(
            code::COUNT,
            format!("YDG canvas height {height} != frame height sum {total_height}"),
        ));
    }
    Ok(Ydg {
        width,
        height,
        frames,
    })
}

pub struct QoiImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

pub fn decode_qoi(bytes: &[u8], expect: (u16, u16)) -> Result<QoiImage, Diag> {
    if bytes.len() < 22 || &bytes[..4] != b"qoif" {
        return Err(broken(code::MAGIC, "QOI header magic mismatch"));
    }
    let width = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let height = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let channels = bytes[12];
    let colorspace = bytes[13];
    if width == 0 || height == 0 || width > 0x2000 || height > 0x2000 {
        return Err(broken(
            code::LIMIT,
            format!("invalid QOI size: {width}x{height}"),
        ));
    }
    if channels != 3 && channels != 4 {
        return Err(broken(
            code::LIMIT,
            format!("invalid QOI channels: {channels}"),
        ));
    }
    if colorspace > 1 {
        return Err(broken(
            code::LIMIT,
            format!("invalid QOI colorspace: {colorspace}"),
        ));
    }
    if u32::from(expect.0) != width || u32::from(expect.1) != height {
        return Err(broken(
            code::COUNT,
            format!(
                "QOI size {width}x{height} disagrees with the YDG frame table {}x{}",
                expect.0, expect.1
            ),
        ));
    }

    let pixels = u64::from(width) * u64::from(height);
    if u64::from(height) > 400_000_000 / u64::from(width) || pixels > 64 * 1024 * 1024 {
        return Err(broken(
            code::LIMIT,
            format!("QOI pixel count over the limit: {width}x{height}"),
        ));
    }

    let mut out = Vec::with_capacity((pixels * 4) as usize);
    let mut index = [[0u8; 4]; 64];
    let mut px = [0u8, 0, 0, 255];
    let mut p = 14usize;
    let mut produced = 0u64;
    while produced < pixels {
        let op = *bytes.get(p).ok_or_else(|| {
            broken(
                code::TRUNCATED,
                "QOI data truncated before the pixels complete",
            )
        })?;
        p += 1;
        match op {
            0x00..=0x3f => px = index[op as usize],
            0x40..=0x7f => {
                px[0] = px[0].wrapping_add(((op >> 4) & 3).wrapping_sub(2));
                px[1] = px[1].wrapping_add(((op >> 2) & 3).wrapping_sub(2));
                px[2] = px[2].wrapping_add((op & 3).wrapping_sub(2));
            }
            0x80..=0xbf => {
                let b2 = *bytes
                    .get(p)
                    .ok_or_else(|| broken(code::TRUNCATED, "QOI LUMA missing its second byte"))?;
                p += 1;
                let dg = (op & 0x3f).wrapping_sub(32);
                px[0] = px[0].wrapping_add(dg.wrapping_add((b2 >> 4).wrapping_sub(8)));
                px[1] = px[1].wrapping_add(dg);
                px[2] = px[2].wrapping_add(dg.wrapping_add((b2 & 0x0f).wrapping_sub(8)));
            }
            0xc0..=0xfd => {
                let run = usize::from(op & 0x3f) + 1;
                for _ in 0..run.min((pixels - produced) as usize) {
                    out.extend_from_slice(&px);
                }
                produced += run as u64;
                index[(usize::from(px[0]) * 3
                    + usize::from(px[1]) * 5
                    + usize::from(px[2]) * 7
                    + usize::from(px[3]) * 11)
                    % 64] = px;
                continue;
            }
            0xfe => {
                let rgb = bytes
                    .get(p..p + 3)
                    .ok_or_else(|| broken(code::TRUNCATED, "QOI RGB payload truncated"))?;
                px[0] = rgb[0];
                px[1] = rgb[1];
                px[2] = rgb[2];
                p += 3;
            }
            0xff => {
                let rgba = bytes
                    .get(p..p + 4)
                    .ok_or_else(|| broken(code::TRUNCATED, "QOI RGBA payload truncated"))?;
                px = [rgba[0], rgba[1], rgba[2], rgba[3]];
                p += 4;
            }
        }
        out.extend_from_slice(&px);
        produced += 1;
        index[(usize::from(px[0]) * 3
            + usize::from(px[1]) * 5
            + usize::from(px[2]) * 7
            + usize::from(px[3]) * 11)
            % 64] = px;
    }
    Ok(QoiImage {
        width,
        height,
        rgba: out,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn qoi_2px() -> Vec<u8> {
        let mut out = Vec::new();
        out.extend_from_slice(b"qoif");
        out.extend_from_slice(&2u32.to_be_bytes());
        out.extend_from_slice(&1u32.to_be_bytes());
        out.push(4);
        out.push(0);
        out.push(0xff);
        out.extend_from_slice(&[10, 20, 30, 40]);
        out.push(0xc0);
        out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
        out
    }

    #[test]
    fn qoi_decodes_rgba_pixels() {
        let img = decode_qoi(&qoi_2px(), (2, 1)).unwrap();
        assert_eq!(img.width, 2);
        assert_eq!(img.height, 1);
        assert_eq!(img.rgba, vec![10, 20, 30, 40, 10, 20, 30, 40]);
    }

    #[test]
    fn qoi_rejects_size_mismatch() {
        assert!(decode_qoi(&qoi_2px(), (3, 1)).is_err());
    }

    #[test]
    fn qoi_accepts_wide_frame_beyond_naive_pixel_cap() {
        let w = 1920u32;
        let h = 270u32;
        let mut out = Vec::new();
        out.extend_from_slice(b"qoif");
        out.extend_from_slice(&w.to_be_bytes());
        out.extend_from_slice(&h.to_be_bytes());
        out.push(4);
        out.push(0);
        let mut left = (w * h) as usize;
        while left > 0 {
            let n = left.min(62);
            out.push(0xc0 | ((n - 1) as u8));
            left -= n;
        }
        out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
        let img = decode_qoi(&out, (w as u16, h as u16)).unwrap();
        assert_eq!(img.width, w);
        assert_eq!(img.height, h);
        assert_eq!(img.rgba.len(), (w * h * 4) as usize);
    }

    #[test]
    fn ydg_parses_single_frame() {
        let frame = qoi_2px();
        let mut ydg = vec![0u8; FRAME_TABLE + 16];
        ydg[..12].copy_from_slice(&MAGIC);
        ydg[0x14..0x18].copy_from_slice(&((FRAME_TABLE + 16 + frame.len()) as u32).to_le_bytes());
        ydg[0x20..0x22].copy_from_slice(&2u16.to_le_bytes());
        ydg[0x22..0x24].copy_from_slice(&1u16.to_le_bytes());
        ydg[0x30..0x34].copy_from_slice(&1u32.to_le_bytes());
        let off = (FRAME_TABLE + 16) as u32;
        ydg[0x34..0x38].copy_from_slice(&off.to_le_bytes());
        ydg[0x38..0x3c].copy_from_slice(&(frame.len() as u32).to_le_bytes());
        ydg[0x3c] = 0;
        ydg[0x3e..0x40].copy_from_slice(&1u16.to_le_bytes());
        ydg.extend_from_slice(&frame);
        let parsed = parse(&ydg).unwrap();
        assert_eq!(parsed.width, 2);
        assert_eq!(parsed.height, 1);
        assert_eq!(parsed.frames.len(), 1);
        assert_eq!(parsed.frames[0].codec, YdgCodec::Qoi);
        let img = decode_qoi(parsed.frames[0].bytes, (2, 1)).unwrap();
        assert_eq!(img.rgba[0..4], [10, 20, 30, 40]);
    }
}
