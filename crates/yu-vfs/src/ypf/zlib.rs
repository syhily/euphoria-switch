use super::*;

pub fn zlib_prefix(raw: &[u8], want: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; want];
    let mut decoder = Decompress::new(true);
    decoder
        .decompress(raw, &mut out, FlushDecompress::Finish)
        .ok()?;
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
        return Err(format!(
            "decompressed {produced} bytes, index declares {expected}"
        ));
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
        return Err(format!(
            "decompressed {produced} bytes, index declares {expected}"
        ));
    }
    out.truncate(want);
    Ok(out)
}
