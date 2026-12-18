use crate::code;
use crate::container::{read_header, u32_at};
use yu_diag::{Boundary, Diag};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct YstdHeader {
    pub version: u32,

    pub var_count: u32,

    pub unknown: u32,
}

impl YstdHeader {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let header = read_header(buf, origin, b"YSTD")?;
        if buf.len() < 16 {
            return Err(crate::container::truncated(
                origin,
                16,
                buf.len(),
                "YSTD header",
            ));
        }
        let var_count = u32_at(buf, 8);
        if var_count == u32::MAX {
            return Err(Diag::fatal(code::LIMIT, Boundary::Format)
                .at_data(origin, 8)
                .with_detail("YSTD varCount = u32::MAX; slot count varCount+1 overflows"));
        }
        Ok(Self {
            version: header.version,
            var_count,
            unknown: u32_at(buf, 0x0c),
        })
    }

    #[must_use]
    pub const fn slot_count(&self) -> u32 {
        self.var_count.saturating_add(1)
    }
}
