use std::io::Write;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::save::yssd::reader::YssdEntry;
use crate::save::yssd::zlib_compress_level1;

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

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum BlockCodec {
    #[default]
    Zlib,

    Snappy,
}

impl BlockCodec {
    pub fn parse(value: &str) -> Result<Self, String> {
        match value.trim().to_ascii_lowercase().as_str() {
            "zlib" => Ok(Self::Zlib),
            "snappy" => Ok(Self::Snappy),
            other => Err(format!("save_codec accepts only zlib|snappy, got `{other}`")),
        }
    }

    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Zlib => "zlib",
            Self::Snappy => "snappy",
        }
    }

    pub const fn default_container_version(self) -> u32 {
        match self {
            Self::Zlib => 0x1e0,
            Self::Snappy => 0x1e1,
        }
    }

    pub(super) fn compress(self, raw: &[u8]) -> Vec<u8> {
        match self {
            Self::Zlib => zlib_compress_level1(raw),
            Self::Snappy => crate::snappy::compress(raw),
        }
    }

    #[must_use]
    pub fn detect(entry: &YssdEntry) -> Option<Self> {
        if entry.raw.is_some() || entry.dno == MEM_PACK_DNO || entry.btype > 1 {
            return None;
        }
        Some(if looks_like_zlib(&entry.compressed) {
            Self::Zlib
        } else {
            Self::Snappy
        })
    }
}

pub const MEM_PACK_DNO: u32 = 1024;

pub(super) fn looks_like_zlib(src: &[u8]) -> bool {
    match src {
        [cmf, flg, ..] => cmf & 0x0f == 8 && (u32::from(*cmf) * 256 + u32::from(*flg)) % 31 == 0,
        _ => false,
    }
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
