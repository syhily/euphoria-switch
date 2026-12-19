use flate2::Decompress;
use flate2::FlushDecompress;
use flate2::Status;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;

use crate::ypf::MAX_INFLATE_BYTES;

pub fn zlib_prefix(raw: &[u8], want: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; want];
    let mut decoder = Decompress::new(true);
    decoder.decompress(raw, &mut out, FlushDecompress::Finish).ok()?;
    (decoder.total_out() as usize == want).then_some(out)
}

pub(super) fn zlib_header_raw_payload(raw: &[u8], expected: u32) -> Result<Vec<u8>, String> {
    if !looks_like_zlib_header(raw) {
        return Err("not a zlib header".to_string());
    }
    let want = expected as usize;
    if want > MAX_INFLATE_BYTES {
        return Err(format!("raw deflate expected size {expected} exceeds cap"));
    }
    let body = &raw[2..];
    let mut out = vec![0u8; want + 1];
    let mut decoder = Decompress::new(false);
    let status = decoder
        .decompress(body, &mut out, FlushDecompress::Finish)
        .map_err(|error| format!("raw deflate failed: {error}"))?;
    let produced = decoder.total_out() as usize;
    if produced > want {
        return Err(format!(
            "raw deflate too long: decompressed {produced} bytes, index declares {expected}"
        ));
    }
    if status != Status::StreamEnd {
        return Err("raw deflate unterminated: input exhausted".to_string());
    }
    let consumed = decoder.total_in() as usize;
    if consumed != body.len() {
        return Err(format!(
            "{} trailing bytes after raw deflate; not the no-Adler form",
            body.len() - consumed
        ));
    }
    if produced != want {
        return Err(format!("decompressed {produced} bytes, index declares {expected}"));
    }
    out.truncate(want);
    Ok(out)
}

pub(super) fn zlib_payload(raw: &[u8], expected: u32) -> Result<Vec<u8>, String> {
    let want = expected as usize;
    if want > MAX_INFLATE_BYTES {
        return Err(format!("zlib expected size {expected} exceeds cap"));
    }
    let mut out = vec![0u8; want + 1];
    let mut decoder = Decompress::new(true);
    let status = decoder
        .decompress(raw, &mut out, FlushDecompress::Finish)
        .map_err(|error| format!("zlib inflate failed: {error}"))?;
    let produced = decoder.total_out() as usize;
    if status != Status::StreamEnd || produced != want {
        return Err(format!("decompressed {produced} bytes, index declares {expected}"));
    }
    out.truncate(want);
    Ok(out)
}

pub fn decompress_payload(raw: &[u8], expected: u32, origin: &[u8], offset: u64) -> Result<Vec<u8>, Diag> {
    let zlib_error = match zlib_payload(raw, expected) {
        Ok(out) => return Ok(out),
        Err(error) => error,
    };

    let raw_zlib_error = if looks_like_zlib_header(raw) {
        match zlib_header_raw_payload(raw, expected) {
            Ok(out) => return Ok(out),
            Err(error) => Some(error),
        }
    } else {
        None
    };
    let snappy_error = match snappy_payload(raw, expected) {
        Ok(out) => return Ok(out),
        Err(error) => error,
    };
    let wz_note = match wz_unscramble(raw) {
        Some(unscrambled) => {
            if let Ok(out) = zlib_payload(&unscrambled, expected) {
                return Ok(out);
            }
            if let Ok(out) = zlib_header_raw_payload(&unscrambled, expected) {
                return Ok(out);
            }
            if let Ok(out) = snappy_payload(&unscrambled, expected) {
                return Ok(out);
            }
            "; zlib/snappy still does not close after the wz inverse transform"
        }
        None => "",
    };
    let raw_zlib_note = raw_zlib_error
        .map(|error| format!("; zlib(no-adler): {error}"))
        .unwrap_or_default();
    Err(Diag::fatal(code::vfs::YPF_DECOMPRESS, Boundary::Data)
        .at_data(origin.to_vec(), offset)
        .with_detail(format!(
            "zlib: {zlib_error}{raw_zlib_note}; snappy: {snappy_error}{wz_note}"
        )))
}

pub fn looks_like_zlib_header(raw: &[u8]) -> bool {
    raw.len() >= 2
        && raw[0] & 0x0f == 8
        && raw[0] >> 4 <= 7
        && raw[1] & 0x20 == 0
        && u16::from_be_bytes([raw[0], raw[1]]) % 31 == 0
}

pub(super) fn snappy_payload(raw: &[u8], expected: u32) -> Result<Vec<u8>, String> {
    match yu_format::snappy::decompress(raw, expected) {
        Ok(out) if out.len() as u64 == u64::from(expected) => Ok(out),
        Ok(out) => Err(format!("decompressed {} bytes, index declares {}", out.len(), expected)),
        Err(error) => Err(error),
    }
}

pub(super) fn wz_unscramble(raw: &[u8]) -> Option<Vec<u8>> {
    if raw.len() < 8 {
        return None;
    }
    let d0 = u32::from_le_bytes(raw[0..4].try_into().ok()?);
    if d0 & 0xff != 0x5a {
        return None;
    }
    let mut out = raw.to_vec();
    out[0..4].copy_from_slice(&(d0 ^ 0x0040_fb22).to_le_bytes());
    let d1 = u32::from_le_bytes(raw[4..8].try_into().ok()?) ^ raw.len() as u32;
    out[4..8].copy_from_slice(&d1.to_le_bytes());
    Some(out)
}
