use flate2::read::ZlibDecoder;
use std::io::Read as _;
use yu_log::{Boundary, Diag};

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

#[cfg(test)]
mod tests {
    use super::*;

    fn header(width: u32, height: u32, method: u32) -> Vec<u8> {
        let mut out = vec![0u8; HEADER_BYTES];
        out[..4].copy_from_slice(MAGIC);
        out[0x04..0x08].copy_from_slice(&width.to_le_bytes());
        out[0x08..0x0c].copy_from_slice(&height.to_le_bytes());
        out[0x0c..0x10].copy_from_slice(&32u32.to_le_bytes());
        out[0x10..0x14].copy_from_slice(&method.to_le_bytes());
        out
    }

    fn zlib(data: &[u8]) -> Vec<u8> {
        use flate2::write::ZlibEncoder;
        use std::io::Write as _;
        let mut encoder = ZlibEncoder::new(Vec::new(), flate2::Compression::default());
        encoder.write_all(data).expect("zlib write");
        encoder.finish().expect("zlib finish")
    }

    #[test]
    fn method1_zero_raw_first_stream_still_advances_offset() {
        let mut bytes = header(1, 1, 1);
        let empty = zlib(&[]);
        let pixel = zlib(&[0, 0, 0, 0]);
        bytes[0x20..0x24].copy_from_slice(&0u32.to_le_bytes());
        bytes[0x24..0x28].copy_from_slice(&(empty.len() as u32).to_le_bytes());
        bytes[0x30..0x34].copy_from_slice(&4u32.to_le_bytes());
        bytes[0x34..0x38].copy_from_slice(&(pixel.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&empty);
        bytes.extend_from_slice(&pixel);
        let image = decode(&bytes).expect("decode");
        assert_eq!(image.rgba, vec![0, 0, 0, 0]);
    }

    #[test]
    fn method0_stored_bgra_becomes_rgba() {
        let mut bytes = header(2, 1, 0);

        bytes.extend_from_slice(&[10, 20, 30, 255, 1, 2, 3, 4]);
        let image = decode(&bytes).expect("decode");
        assert_eq!((image.width, image.height), (2, 1));
        assert_eq!(image.rgba, vec![30, 20, 10, 255, 3, 2, 1, 4]);
    }

    #[test]
    fn method1_two_zlib_streams_concatenate_in_order() {
        let mut bytes = header(3, 2, 1);
        let row1 = [1u8, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255];
        let row2 = [11u8, 12, 13, 255, 14, 15, 16, 255, 17, 18, 19, 255];
        let packed1 = zlib(&row1);
        let packed2 = zlib(&row2);
        bytes[0x20..0x24].copy_from_slice(&(row1.len() as u32).to_le_bytes());
        bytes[0x24..0x28].copy_from_slice(&(packed1.len() as u32).to_le_bytes());
        bytes[0x30..0x34].copy_from_slice(&(row2.len() as u32).to_le_bytes());
        bytes[0x34..0x38].copy_from_slice(&(packed2.len() as u32).to_le_bytes());
        bytes.extend_from_slice(&packed1);
        bytes.extend_from_slice(&packed2);
        let image = decode(&bytes).expect("decode");
        let mut expect = Vec::new();
        for row in [row1, row2] {
            for px in row.chunks_exact(4) {
                expect.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
            }
        }
        assert_eq!(image.rgba, expect);
    }

    #[test]
    fn rejects_unsupported_method_and_bad_lengths() {
        let mut bytes = header(1, 1, 2);
        bytes.extend_from_slice(&[0, 0, 0, 0]);
        assert!(decode(&bytes).is_err(), "method 2 must fail explicitly");

        let mut bytes = header(1, 1, 1);
        bytes[0x20..0x24].copy_from_slice(&8u32.to_le_bytes());
        bytes[0x24..0x28].copy_from_slice(&0u32.to_le_bytes());
        bytes[0x30..0x34].copy_from_slice(&4u32.to_le_bytes());
        bytes[0x34..0x38].copy_from_slice(&0u32.to_le_bytes());
        assert!(
            decode(&bytes).is_err(),
            "raw1+raw2 must equal the pixel bytes"
        );
    }

    #[test]
    fn respects_official_dimension_limit() {
        let bytes = header(MAX_DIMENSION + 1, 1, 0);
        assert!(
            decode(&bytes).is_err(),
            "sizes above 0x2000 must be rejected"
        );
    }
}
