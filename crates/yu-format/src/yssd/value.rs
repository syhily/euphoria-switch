use super::*;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YssdValue {
    pub ty: YssdValueType,

    pub dims: Vec<u32>,

    pub data: Vec<u8>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YssdValueType {
    Int,
    Flt,
    Str,
}

impl YssdValueType {
    pub const fn code(self) -> u32 {
        match self {
            YssdValueType::Int => 1,
            YssdValueType::Flt => 2,
            YssdValueType::Str => 3,
        }
    }

    pub(super) fn parse(code: u32) -> Option<Self> {
        match code {
            1 => Some(YssdValueType::Int),
            2 => Some(YssdValueType::Flt),
            3 => Some(YssdValueType::Str),
            _ => None,
        }
    }
}

impl YssdValue {
    #[must_use]
    pub fn element_count(&self) -> u64 {
        self.dims
            .iter()
            .map(|&d| u64::from(d))
            .product::<u64>()
            .max(if self.dims.is_empty() { 1 } else { 0 })
    }

    pub fn parse(raw: &[u8], origin: &[u8], dno: u32) -> Result<Self, Diag> {
        if raw.len() < 8 {
            return Err(truncated(origin, 8, raw.len(), "YSSD value payload header"));
        }
        let Some(ty) = YssdValueType::parse(u32_at(raw, 0)) else {
            return Err(Diag::fatal(code::COUNT, Boundary::Format)
                .at_data(origin, 0)
                .with_detail(format!(
                    "DNO={dno}: value type {} outside 1(INT)/2(FLT)/3(STR)",
                    u32_at(raw, 0)
                )));
        };
        let dim = u32_at(raw, 4) as usize;
        if dim > 8 {
            return Err(Diag::fatal(code::LIMIT, Boundary::Format)
                .at_data(origin, 4)
                .with_detail(format!(
                    "DNO={dno}: dimensions {dim} > 8 (engine caps the family at 900000)"
                )));
        }
        let dims_at = 8;
        let dlen_at = dims_at + dim * 4;
        if raw.len() < dlen_at + 4 {
            return Err(truncated(
                origin,
                dlen_at + 4,
                raw.len(),
                "YSSD value payload boundary",
            ));
        }
        let dims: Vec<u32> = raw[dims_at..dlen_at]
            .chunks_exact(4)
            .map(u32_at_nocopy)
            .collect();
        let dlen = u32_at(raw, dlen_at) as usize;
        let data_at = dlen_at + 4;
        if dlen > raw.len().saturating_sub(data_at) {
            return Err(truncated(
                origin,
                data_at + dlen,
                raw.len(),
                "YSSD value payload data",
            ));
        }
        let data = raw[data_at..data_at + dlen].to_vec();

        let elements = match ty {
            YssdValueType::Int | YssdValueType::Flt => {
                let count = dims
                    .iter()
                    .map(|&d| u64::from(d))
                    .product::<u64>()
                    .max(if dims.is_empty() { 1 } else { 0 });
                count.saturating_mul(8)
            }
            YssdValueType::Str => {
                let count = dims
                    .iter()
                    .map(|&d| u64::from(d))
                    .product::<u64>()
                    .max(if dims.is_empty() { 1 } else { 0 });
                let mut consumed = 0u64;
                let mut cursor = 0usize;
                for i in 0..count {
                    if cursor + 4 > data.len() {
                        return Err(truncated(
                            origin,
                            data_at + cursor + 4,
                            data_at + data.len(),
                            &format!("DNO={dno}: STR element [{i}] length header"),
                        ));
                    }
                    let len = u32_at(&data[cursor..], 0) as u64;
                    cursor += 4;
                    if cursor + len as usize > data.len() {
                        return Err(truncated(
                            origin,
                            data_at + cursor + len as usize,
                            data_at + data.len(),
                            &format!("DNO={dno}: STR element [{i}] content"),
                        ));
                    }
                    cursor += len as usize;
                    consumed = cursor as u64;
                }
                consumed
            }
        };
        if dlen as u64 != elements {
            return Err(Diag::fatal(code::COUNT, Boundary::Format)
                .at_data(origin, dlen_at as u64)
                .with_detail(format!(
                    "DNO={dno}: data length {dlen} disagrees with type/dimensions (expected {elements})"
                )));
        }
        Ok(Self { ty, dims, data })
    }

    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(12 + self.dims.len() * 4 + self.data.len());
        out.extend_from_slice(&self.ty.code().to_le_bytes());
        out.extend_from_slice(&(self.dims.len() as u32).to_le_bytes());
        for &d in &self.dims {
            out.extend_from_slice(&d.to_le_bytes());
        }
        out.extend_from_slice(&(self.data.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.data);
        out
    }
}

pub(super) fn u32_at_nocopy(cell: &[u8]) -> u32 {
    u32::from_le_bytes([cell[0], cell[1], cell[2], cell[3]])
}
