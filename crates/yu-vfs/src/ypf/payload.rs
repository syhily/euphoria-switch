use flate2::Decompress;
use flate2::FlushDecompress;
use flate2::Status;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;

use crate::ypf::MAX_INFLATE_BYTES;

pub fn looks_like_zlib_header(raw: &[u8]) -> bool {
    raw.len() >= 2
        && raw[0] & 0x0f == 8
        && raw[0] >> 4 <= 7
        && raw[1] & 0x20 == 0
        && u16::from_be_bytes([raw[0], raw[1]]) % 31 == 0
}

pub fn zlib_prefix(raw: &[u8], want: usize) -> Option<Vec<u8>> {
    let mut out = vec![0u8; want];
    let mut decoder = Decompress::new(true);
    decoder.decompress(raw, &mut out, FlushDecompress::Finish).ok()?;
    (decoder.total_out() as usize == want).then_some(out)
}

pub fn decompress_payload(raw: &[u8], expected: u32, origin: &[u8], offset: u64) -> Result<Vec<u8>, Diag> {
    let want = expected as usize;
    if want > MAX_INFLATE_BYTES {
        return Err(Diag::fatal(code::vfs::YPF_DECOMPRESS, Boundary::Data)
            .at_data(origin.to_vec(), offset)
            .with_detail(format!(
                "expected size {expected} exceeds the {MAX_INFLATE_BYTES}-byte cap"
            )));
    }
    let mut out = vec![0u8; want + 1];
    let mut decoder = Decompress::new(true);
    let result = decoder.decompress(raw, &mut out, FlushDecompress::Finish);
    match result {
        Ok(Status::StreamEnd)
            if (decoder.total_out() as usize) == want && (decoder.total_in() as usize) == raw.len() =>
        {
            out.truncate(want);
            Ok(out)
        }
        other => Err(Diag::fatal(code::vfs::YPF_DECOMPRESS, Boundary::Data)
            .at_data(origin.to_vec(), offset)
            .with_detail(format!(
                "zlib inflate failed: status={other:?}, produced={} expected={want}, consumed={} input={}",
                decoder.total_out(),
                decoder.total_in(),
                raw.len()
            ))),
    }
}
