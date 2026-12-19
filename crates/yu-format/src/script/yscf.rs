mod parse;

use parse::parse_layout;
use yu_diag::Diag;

use crate::container::read_build_header;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Yscf {
    pub version: u32,
    pub width: u32,
    pub height: u32,
    pub flag_18: u32,
    pub image_ext_order: [u8; 8],
    pub sound_ext_order: [u8; 4],
    pub flag_28: u32,
    pub switches: [u8; 8],
    pub file_priority_raw: [u32; 7],
    pub unknown_34: [u8; 0x14],
    pub unknown_48: u32,
    pub title: Vec<u8>,
}

impl Yscf {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        Self::parse_impl(buf, origin, false)
    }

    pub fn parse_lenient(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        Self::parse_impl(buf, origin, true)
    }

    fn parse_impl(buf: &[u8], origin: &[u8], lenient: bool) -> Result<Self, Diag> {
        let header = read_build_header(buf, origin, b"YSCF")?;
        parse_layout(buf, origin, header.version, lenient)
    }
}
