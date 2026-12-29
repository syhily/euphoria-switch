use std::fmt;

use crate::deko3d::CODE_MEMORY_SIZE;
use crate::deko3d::align_up;
use crate::deko3d::ffi::DK_SHADER_CODE_ALIGNMENT;
use crate::deko3d::ffi::DK_SHADER_CODE_UNUSABLE_SIZE;

pub const DKSH_MAGIC: u32 = 0x4853_4b44;
pub const DKSH_HEADER_BYTES: usize = 24;
pub const DKSH_PROGRAM_HEADER_BYTES: usize = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DkshError {
    Truncated,
    BadMagic(u32),
    UnsupportedProgramCount(u32),
    SectionOutOfBounds,
}

impl fmt::Display for DkshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "DKSH buffer is smaller than the 24-byte header"),
            Self::BadMagic(magic) => write!(f, "bad DKSH magic 0x{magic:08x}"),
            Self::UnsupportedProgramCount(n) => write!(f, "DKSH has {n} programs, expected exactly 1"),
            Self::SectionOutOfBounds => write!(f, "DKSH sections point outside the file"),
        }
    }
}

impl std::error::Error for DkshError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DkshLayout {
    pub code_offset: u32,
    pub code_size: u32,
    pub programs_offset: u32,
    pub program_count: u32,
}

impl DkshLayout {
    pub fn program_header_offset(&self) -> usize {
        self.programs_offset as usize
    }

    pub fn code_end(&self) -> u64 {
        u64::from(self.code_offset) + u64::from(self.code_size)
    }
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, DkshError> {
    let slice = bytes.get(offset..offset + 4).ok_or(DkshError::Truncated)?;
    <[u8; 4]>::try_from(slice)
        .map(u32::from_le_bytes)
        .map_err(|_| DkshError::Truncated)
}

pub fn parse_dksh(bytes: &[u8]) -> Result<DkshLayout, DkshError> {
    if bytes.len() < DKSH_HEADER_BYTES {
        return Err(DkshError::Truncated);
    }
    let magic = read_u32_le(bytes, 0)?;
    if magic != DKSH_MAGIC {
        return Err(DkshError::BadMagic(magic));
    }
    let control_offset = read_u32_le(bytes, 8)?;
    let code_offset = control_offset;
    let code_size = read_u32_le(bytes, 12)?;
    let programs_offset = read_u32_le(bytes, 16)?;
    let program_count = read_u32_le(bytes, 20)?;

    if program_count != 1 {
        return Err(DkshError::UnsupportedProgramCount(program_count));
    }
    let end = u64::from(code_offset) + u64::from(code_size);
    let prog_start = u64::from(programs_offset);
    let prog_end = prog_start + DKSH_PROGRAM_HEADER_BYTES as u64;
    if end > bytes.len() as u64
        || prog_end > u64::from(control_offset)
        || read_u32_le(bytes, 4)? != DKSH_HEADER_BYTES as u32
        || !programs_offset.is_multiple_of(4)
        || code_size == 0
        || !code_size.is_multiple_of(DK_SHADER_CODE_ALIGNMENT)
        || !control_offset.is_multiple_of(DK_SHADER_CODE_ALIGNMENT)
        || programs_offset < (DKSH_HEADER_BYTES as u32)
        || code_offset < DKSH_HEADER_BYTES as u32
    {
        return Err(DkshError::SectionOutOfBounds);
    }

    Ok(DkshLayout {
        code_offset,
        code_size,
        programs_offset,
        program_count,
    })
}

pub fn aligned_code_offset(used: u32) -> u32 {
    u32::try_from(align_up(u64::from(used), u64::from(DK_SHADER_CODE_ALIGNMENT))).unwrap_or(u32::MAX)
}

pub fn code_fits_in_budget(used: u32, code_size: u32) -> bool {
    let aligned = align_up(u64::from(used), u64::from(DK_SHADER_CODE_ALIGNMENT));
    let limit = u64::from(CODE_MEMORY_SIZE - DK_SHADER_CODE_UNUSABLE_SIZE);
    aligned.saturating_add(u64::from(code_size)) <= limit
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DkshCost {
    pub num_gprs: u32,
    pub per_warp_scratch_bytes: u32,
    pub code_size_bytes: u32,
}

pub fn program_cost(layout: &DkshLayout, bytes: &[u8]) -> Result<DkshCost, DkshError> {
    let base = layout.program_header_offset();
    Ok(DkshCost {
        num_gprs: read_u32_le(bytes, base + 8)?,
        per_warp_scratch_bytes: read_u32_le(bytes, base + 20)?,
        code_size_bytes: layout.code_size,
    })
}
