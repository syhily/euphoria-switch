use flate2::read::ZlibDecoder;
use std::io::Read as _;
use yu_diag::{Boundary, Diag};

use crate::code;
use crate::container::{truncated, u32_at};

pub const MAGIC: &[u8; 4] = b"YCG\0";

pub const HEADER_BYTES: usize = 0x38;

pub const MAX_DIMENSION: u32 = 0x2000;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YcgImage {
    pub width: u32,
    pub height: u32,
    pub rgba: Vec<u8>,
}

#[must_use]
pub fn is_ycg(bytes: &[u8]) -> bool {
    bytes.starts_with(MAGIC)
}

pub fn decode(bytes: &[u8]) -> Result<YcgImage, Diag> {
    if bytes.len() < HEADER_BYTES {
        return Err(truncated(bytes, HEADER_BYTES, bytes.len(), "YCG header"));
    }
    if !is_ycg(bytes) {
        return Err(Diag::fatal(code::MAGIC, Boundary::Format)
            .with_detail(format!("YCG magic mismatch: {:02x?}", &bytes[..4])));
    }
    let width = u32_at(bytes, 0x04);
    let height = u32_at(bytes, 0x08);
    if width == 0 || height == 0 {
        return Err(Diag::fatal(code::LIMIT, Boundary::Format)
            .with_detail(format!("YCG zero size: {width}x{height}")));
    }
    if width > MAX_DIMENSION || height > MAX_DIMENSION {
        return Err(
            Diag::fatal(code::LIMIT, Boundary::Format).with_detail(format!(
                "YCG size exceeds the official cap {MAX_DIMENSION}: {width}x{height}"
            )),
        );
    }
    let expected = (width as usize)
        .checked_mul(height as usize)
        .and_then(|px| px.checked_mul(4))
        .ok_or_else(|| {
            Diag::fatal(code::LIMIT, Boundary::Format)
                .with_detail(format!("YCG pixel byte overflow: {width}x{height}"))
        })?;
    let method = u32_at(bytes, 0x10);
    let mut pixels = Vec::with_capacity(expected);
    match method {
        0 => {
            let body = &bytes[HEADER_BYTES..];
            if body.len() < expected {
                return Err(truncated(
                    bytes,
                    HEADER_BYTES + expected,
                    bytes.len(),
                    "YCG raw pixels",
                ));
            }
            pixels.extend_from_slice(&body[..expected]);
        }

        1 => {
            let raw1 = u32_at(bytes, 0x20) as usize;
            let packed1 = u32_at(bytes, 0x24) as usize;
            let raw2 = u32_at(bytes, 0x30) as usize;
            let packed2 = u32_at(bytes, 0x34) as usize;
            if raw1.checked_add(raw2) != Some(expected) {
                return Err(
                    Diag::fatal(code::YCG_CODEC, Boundary::Format).with_detail(format!(
                        "YCG segment lengths raw1={raw1}+raw2={raw2} != pixel bytes {expected}"
                    )),
                );
            }
            let mut offset = HEADER_BYTES;
            for (packed, raw, which) in [(packed1, raw1, 1u8), (packed2, raw2, 2u8)] {
                let end = offset.checked_add(packed).ok_or_else(|| {
                    Diag::fatal(code::LIMIT, Boundary::Format)
                        .with_detail("YCG compressed stream offset overflow".to_string())
                })?;
                if end > bytes.len() {
                    return Err(truncated(bytes, end, bytes.len(), "YCG zlib stream"));
                }

                if raw == 0 {
                    offset = end;
                    continue;
                }
                let mut decoder = ZlibDecoder::new(&bytes[offset..end]);
                let mut decoded = Vec::with_capacity(raw);
                decoder.read_to_end(&mut decoded).map_err(|error| {
                    Diag::fatal(code::YCG_CODEC, Boundary::Format).with_detail(format!(
                        "YCG segment {which} zlib decompress failed: {error}"
                    ))
                })?;
                if decoded.len() != raw {
                    return Err(Diag::fatal(code::YCG_CODEC, Boundary::Format).with_detail(
                        format!(
                            "YCG segment {which} length mismatch: header {raw}, got {}",
                            decoded.len()
                        ),
                    ));
                }
                pixels.extend_from_slice(&decoded);
                offset = end;
            }
        }
        other => {
            return Err(
                Diag::fatal(code::YCG_UNSUPPORTED, Boundary::Format).with_detail(format!(
                    "YCG method {other} (official pixels use method 0/1 only)"
                )),
            )
        }
    }
    if pixels.len() != expected {
        return Err(
            Diag::fatal(code::YCG_CODEC, Boundary::Format).with_detail(format!(
                "YCG pixel byte mismatch: expected {expected}, got {}",
                pixels.len()
            )),
        );
    }

    for px in pixels.chunks_exact_mut(4) {
        px.swap(0, 2);
    }
    Ok(YcgImage {
        width,
        height,
        rgba: pixels,
    })
}
