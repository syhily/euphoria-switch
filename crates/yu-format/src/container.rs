use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;

pub const BUILD_474_VERSION: u32 = 474;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Header {
    pub version: u32,
    pub word08: u32,
    pub word0c: u32,
}

pub fn read_header(buf: &[u8], origin: &[u8], magic: &[u8; 4]) -> Result<Header, Diag> {
    if buf.len() < 16 {
        return Err(truncated(origin, 16, buf.len(), "container header"));
    }
    if &buf[0..4] != magic {
        return Err(Diag::fatal(code::MAGIC, Boundary::Format)
            .at_data(origin, 0)
            .with_detail(format!(
                "magic mismatch: expected {:?}, got {:?}",
                std::str::from_utf8(magic).unwrap_or("?"),
                String::from_utf8_lossy(&buf[0..4])
            )));
    }
    Ok(Header {
        version: u32_at(buf, 4),
        word08: u32_at(buf, 8),
        word0c: u32_at(buf, 0x0c),
    })
}

pub fn ensure_build_version(version: u32, origin: &[u8], what: &str) -> Result<(), Diag> {
    if version == BUILD_474_VERSION {
        return Ok(());
    }
    Err(Diag::fatal(code::VERSION, Boundary::Format)
        .at_data(origin, 4)
        .with_detail(format!("{what} version {version} is not 474")))
}

pub fn read_build_header(buf: &[u8], origin: &[u8], magic: &[u8; 4]) -> Result<Header, Diag> {
    let header = read_header(buf, origin, magic)?;
    ensure_build_version(
        header.version,
        origin,
        std::str::from_utf8(magic).unwrap_or("container"),
    )?;
    Ok(header)
}

pub fn truncated(origin: &[u8], need: usize, have: usize, what: &str) -> Diag {
    Diag::fatal(code::TRUNCATED, Boundary::Format)
        .at_data(origin, have as u64)
        .with_detail(format!("{what}: needs {need} bytes, got {have} bytes"))
}

pub fn u32_at(buf: &[u8], at: usize) -> u32 {
    u32::from_le_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]])
}

pub fn u16_at(buf: &[u8], at: usize) -> u16 {
    u16::from_le_bytes([buf[at], buf[at + 1]])
}

pub(crate) fn find_nul(buf: &[u8], from: usize, origin: &[u8], what: &str) -> Result<usize, Diag> {
    buf[from..]
        .iter()
        .position(|&b| b == 0)
        .map(|p| from + p)
        .ok_or_else(|| truncated(origin, buf.len() + 1, buf.len(), what))
}
