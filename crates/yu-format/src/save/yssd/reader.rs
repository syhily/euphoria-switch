mod file;

use std::io::Read;

pub use file::YssdSave;
use yu_diag::Diag;

use crate::save::yssd::codec::codec_diag;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YssdEntry {
    pub dno: u32,
    pub btype: u8,
    pub strict: u8,
    pub var_id: u16,
    pub ulen: u32,
    pub compressed: Vec<u8>,
    pub raw: Option<Vec<u8>>,
}

impl YssdEntry {
    pub fn decompress(&self, origin: &[u8]) -> Result<Vec<u8>, Diag> {
        if let Some(raw) = &self.raw {
            return Ok(raw.clone());
        }
        zlib_decompress(&self.compressed, self.ulen, origin, self.dno)
    }
}

pub fn zlib_decompress(src: &[u8], expected_len: u32, origin: &[u8], dno: u32) -> Result<Vec<u8>, Diag> {
    let mut out = Vec::with_capacity(expected_len as usize);
    let mut decoder = flate2::read::ZlibDecoder::new(src);
    decoder
        .read_to_end(&mut out)
        .map_err(|e| codec_diag(origin, dno, format!("zlib decompress failed: {e}")))?;
    if out.len() as u64 != u64::from(expected_len) {
        return Err(codec_diag(
            origin,
            dno,
            format!(
                "zlib decompress length mismatch: header says {}, got {}",
                expected_len,
                out.len()
            ),
        ));
    }
    Ok(out)
}
