use core::fmt;

pub const DKSH_MAGIC: u32 = 0x4853_4b44;
pub const DKSH_HEADER_BYTES: usize = 24;
pub const DKSH_ALIGNMENT: u32 = 256;
pub const DKSH_PROGRAM_HEADER_BYTES: u32 = 64;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DkshError {
    Truncated,
    BadMagic(u32),
    MisalignedHeaderSize(u32),
    MisalignedSectionSize { control: u32, code: u32 },
    NoPrograms,
    ControlOutOfBounds,
    CodeOutOfBounds,
}

impl fmt::Display for DkshError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Truncated => write!(f, "DKSH buffer is smaller than the 24-byte header"),
            Self::BadMagic(magic) => write!(f, "bad DKSH magic 0x{magic:08x}"),
            Self::MisalignedHeaderSize(size) => write!(f, "DKSH header size {size} is smaller than 24"),
            Self::MisalignedSectionSize { control, code } => {
                write!(f, "DKSH section sizes ({control}, {code}) are not 256-byte aligned")
            }
            Self::NoPrograms => write!(f, "DKSH has zero shader programs"),
            Self::ControlOutOfBounds => write!(f, "DKSH control section extends past the buffer"),
            Self::CodeOutOfBounds => write!(f, "DKSH code section extends past the buffer"),
        }
    }
}

impl std::error::Error for DkshError {}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DkshHeader {
    pub control_sz: u32,
    pub code_sz: u32,
    pub programs_off: u32,
    pub num_programs: u32,
}

impl DkshHeader {
    pub fn total_file_bytes(&self) -> u64 {
        u64::from(self.control_sz) + u64::from(self.code_sz)
    }
}

fn read_u32_le(bytes: &[u8], offset: usize) -> Result<u32, DkshError> {
    let slice = bytes.get(offset..offset + 4).ok_or(DkshError::Truncated)?;
    <[u8; 4]>::try_from(slice)
        .map(u32::from_le_bytes)
        .map_err(|_| DkshError::Truncated)
}

pub fn parse_dksh_header(bytes: &[u8]) -> Result<DkshHeader, DkshError> {
    if bytes.len() < DKSH_HEADER_BYTES {
        return Err(DkshError::Truncated);
    }
    let magic = read_u32_le(bytes, 0)?;
    if magic != DKSH_MAGIC {
        return Err(DkshError::BadMagic(magic));
    }
    let header_sz = read_u32_le(bytes, 4)?;
    let control_sz = read_u32_le(bytes, 8)?;
    let code_sz = read_u32_le(bytes, 12)?;
    let programs_off = read_u32_le(bytes, 16)?;
    let num_programs = read_u32_le(bytes, 20)?;
    if header_sz < DKSH_HEADER_BYTES as u32 {
        return Err(DkshError::MisalignedHeaderSize(header_sz));
    }
    if !control_sz.is_multiple_of(DKSH_ALIGNMENT) || !code_sz.is_multiple_of(DKSH_ALIGNMENT) {
        return Err(DkshError::MisalignedSectionSize {
            control: control_sz,
            code: code_sz,
        });
    }
    if num_programs == 0 || programs_off == 0 {
        return Err(DkshError::NoPrograms);
    }
    let header_end = u64::from(programs_off) + u64::from(num_programs) * u64::from(DKSH_PROGRAM_HEADER_BYTES);
    if header_end > u64::from(control_sz) || u64::from(control_sz) > bytes.len() as u64 {
        return Err(DkshError::ControlOutOfBounds);
    }
    if u64::from(control_sz) + u64::from(code_sz) > bytes.len() as u64 {
        return Err(DkshError::CodeOutOfBounds);
    }
    Ok(DkshHeader {
        control_sz,
        code_sz,
        programs_off,
        num_programs,
    })
}
