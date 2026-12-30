use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;

pub const MAGIC: [u8; 12] = *b"YDG\0YU-RIS\0\0";
pub const FRAME_TABLE: usize = 0x34;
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

#[must_use]
pub fn dimensions(bytes: &[u8]) -> Option<(u32, u32)> {
    if !is_ydg(bytes) {
        return None;
    }
    let width = u16::from_le_bytes([bytes[0x20], bytes[0x21]]);
    let height = u16::from_le_bytes([bytes[0x22], bytes[0x23]]);
    (width > 0 && height > 0 && width <= MAX_DIM && height <= MAX_DIM).then_some((u32::from(width), u32::from(height)))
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
        return Err(broken(code::LIMIT, format!("invalid YDG canvas: {width}x{height}")));
    }
    let file_size = u32_at(0x14)? as usize;
    if file_size > bytes.len() {
        return Err(broken(
            code::COUNT,
            format!("YDG header declares {file_size} bytes, file has {}", bytes.len()),
        ));
    }
    let count = u32_at(0x30)? as usize;
    if count == 0 || count > MAX_FRAMES {
        return Err(broken(code::LIMIT, format!("invalid YDG frame count: {count}")));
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
            return Err(broken(code::LIMIT, format!("YDG frame {index} has height 0")));
        }
        let end = offset
            .checked_add(len)
            .ok_or_else(|| broken(code::LIMIT, format!("YDG frame {index} length overflow")))?;
        if end > bytes.len() {
            return Err(broken(
                code::COUNT,
                format!("YDG frame {index} crosses EOF: {offset:#x}+{len:#x} > {}", bytes.len()),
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
    Ok(Ydg { width, height, frames })
}

pub struct QoiImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

fn qoi_header(bytes: &[u8], expect: (u16, u16)) -> Result<(u32, u32), Diag> {
    if bytes.len() < 22 || &bytes[..4] != b"qoif" {
        return Err(broken(code::MAGIC, "QOI header magic mismatch"));
    }
    let width = u32::from_be_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]);
    let height = u32::from_be_bytes([bytes[8], bytes[9], bytes[10], bytes[11]]);
    let channels = bytes[12];
    let colorspace = bytes[13];
    if width == 0 || height == 0 || width > 0x2000 || height > 0x2000 {
        return Err(broken(code::LIMIT, format!("invalid QOI size: {width}x{height}")));
    }
    if channels != 3 && channels != 4 {
        return Err(broken(code::LIMIT, format!("invalid QOI channels: {channels}")));
    }
    if colorspace > 1 {
        return Err(broken(code::LIMIT, format!("invalid QOI colorspace: {colorspace}")));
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
    Ok((width, height))
}

pub fn decode_qoi(bytes: &[u8], expect: (u16, u16)) -> Result<QoiImage, Diag> {
    let (width, height) = qoi_header(bytes, expect)?;
    let mut rgba = vec![0u8; (u64::from(width) * u64::from(height) * 4) as usize];
    qoi_pixels_into(bytes, width, height, &mut rgba, width as usize * 4)?;
    Ok(QoiImage { width, height, rgba })
}

pub fn decode_qoi_into(bytes: &[u8], expect: (u16, u16), out: &mut [u8], stride: usize) -> Result<(), Diag> {
    let (width, height) = qoi_header(bytes, expect)?;
    qoi_pixels_into(bytes, width, height, out, stride)
}

fn put_pixel(
    out: &mut [u8],
    stride: usize,
    row_bytes: usize,
    width: usize,
    pos: &mut usize,
    col: &mut usize,
    px: [u8; 4],
) -> Result<(), Diag> {
    out.get_mut(*pos..*pos + 4)
        .ok_or_else(|| broken(code::LIMIT, "QOI output overruns the destination"))?
        .copy_from_slice(&px);
    *pos += 4;
    *col += 1;
    if *col == width {
        *col = 0;
        *pos += stride - row_bytes;
    }
    Ok(())
}

fn qoi_pixels_into(bytes: &[u8], width: u32, height: u32, out: &mut [u8], stride: usize) -> Result<(), Diag> {
    let row_bytes = width as usize * 4;
    if stride < row_bytes {
        return Err(broken(
            code::LIMIT,
            format!("QOI output stride {stride} is narrower than a {width}-pixel row"),
        ));
    }
    let pixels = u64::from(width) * u64::from(height);
    let mut index = [[0u8; 4]; 64];
    let mut px = [0u8, 0, 0, 255];
    let mut p = 14usize;
    let mut produced = 0u64;
    let mut pos = 0usize;
    let mut col = 0usize;
    while produced < pixels {
        let op = *bytes
            .get(p)
            .ok_or_else(|| broken(code::TRUNCATED, "QOI data truncated before the pixels complete"))?;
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
                    put_pixel(out, stride, row_bytes, width as usize, &mut pos, &mut col, px)?;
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
        put_pixel(out, stride, row_bytes, width as usize, &mut pos, &mut col, px)?;
        produced += 1;
        index[(usize::from(px[0]) * 3 + usize::from(px[1]) * 5 + usize::from(px[2]) * 7 + usize::from(px[3]) * 11)
            % 64] = px;
    }
    Ok(())
}
