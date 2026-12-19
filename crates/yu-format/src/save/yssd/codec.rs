use std::io::Write;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;

pub(super) fn zlib_compress(raw: &[u8], level: u32) -> Vec<u8> {
    let mut encoder =
        flate2::write::ZlibEncoder::new(Vec::with_capacity(raw.len() / 2 + 64), flate2::Compression::new(level));

    let _ = encoder.write_all(raw);
    encoder.finish().expect("ZlibEncoder finish over Vec never fails")
}

pub(super) fn codec_diag(origin: &[u8], dno: u32, detail: String) -> Diag {
    Diag::fatal(code::YSSD_CODEC, Boundary::Format)
        .at_data(origin, 0)
        .with_detail(format!("DNO={dno}: {detail}"))
}

pub(super) fn limit(origin: &[u8], at: u64, what: &str) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(format!("{what} exceeds the representable range"))
}

pub(super) fn assemble_block_body(btype: u8, strict: u8, var_id: u16, raw_len: usize, compressed: &[u8]) -> Vec<u8> {
    let mut out = Vec::with_capacity(12 + compressed.len());
    out.push(btype);
    out.push(strict);
    out.extend_from_slice(&var_id.to_le_bytes());
    out.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    out.extend_from_slice(&(raw_len as u32).to_le_bytes());
    out.extend_from_slice(compressed);
    out
}
