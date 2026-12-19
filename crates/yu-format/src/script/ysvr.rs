use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::read_build_header;
use crate::container::truncated;
use crate::container::u16_at;

#[derive(Clone, Debug, PartialEq)]
pub enum Init {
    None,
    Int(i64),
    Float(f64),
    Str(Vec<u8>),
}

#[derive(Clone, Debug, PartialEq)]
pub struct VarDecl {
    pub kind: u8,
    pub flag: u8,
    pub file_id: u16,
    pub slot: u16,
    pub ty: u8,
    pub dims: Vec<u32>,
    pub init: Init,
}

#[derive(Clone, Debug, PartialEq)]
pub struct VarDecls {
    pub version: u32,
    pub decls: Vec<VarDecl>,
}

impl VarDecls {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let header = read_build_header(buf, origin, b"YSVR")?;
        let count = u16_at(buf, 8) as usize;
        let (decls, consumed) = parse_records(buf, count, origin)?;
        if buf[consumed..].iter().any(|&b| b != 0) {
            return Err(Diag::fatal(code::YSV_FIELD, Boundary::Format)
                .at_data(origin, consumed as u64)
                .with_detail(format!(
                    "ysv.ybn has {} non-zero trailing bytes after {count} records",
                    buf.len() - consumed
                )));
        }
        Ok(Self {
            version: header.version,
            decls,
        })
    }
}

fn parse_records(buf: &[u8], count: usize, origin: &[u8]) -> Result<(Vec<VarDecl>, usize), Diag> {
    const HEAD_LEN: usize = 7;
    let mut at = 0x0ausize;
    let mut decls = Vec::with_capacity(count.min(8192));
    for _ in 0..count {
        let head_end = at
            .checked_add(HEAD_LEN)
            .ok_or_else(|| limit(origin, at as u64, "YSVR record header"))?;
        if head_end > buf.len() {
            return Err(truncated(origin, head_end, buf.len(), "YSVR record header"));
        }
        let kind = buf[at];
        let file_id = u16_at(buf, at + 1);
        let slot = u16_at(buf, at + 3);
        let ty = buf[at + 5];
        let dims = usize::from(buf[at + 6]);
        if !(1..=3).contains(&kind) {
            return Err(Diag::fatal(code::YSV_FIELD, Boundary::Format)
                .at_data(origin, at as u64)
                .with_detail(format!("invalid variable kind byte: {kind}")));
        }
        if !(0..=3).contains(&ty) {
            return Err(Diag::fatal(code::YSV_FIELD, Boundary::Format)
                .at_data(origin, (at + 5) as u64)
                .with_detail(format!("invalid variable type byte: {ty}")));
        }
        at = head_end;
        let mut dim_sizes = Vec::with_capacity(dims);
        for _ in 0..dims {
            let dim_end = at
                .checked_add(4)
                .ok_or_else(|| limit(origin, at as u64, "YSVR dimension table"))?;
            if dim_end > buf.len() {
                return Err(truncated(origin, dim_end, buf.len(), "YSVR dimension table"));
            }
            dim_sizes.push(crate::container::u32_at(buf, at));
            at = dim_end;
        }
        let init = match ty {
            0 => Init::None,
            1 | 2 => {
                let value_end = at
                    .checked_add(8)
                    .ok_or_else(|| limit(origin, at as u64, "YSVR numeric initial value"))?;
                if value_end > buf.len() {
                    return Err(truncated(origin, value_end, buf.len(), "YSVR numeric initial value"));
                }
                let raw = &buf[at..value_end];
                at = value_end;
                let arr: [u8; 8] = raw
                    .get(..8)
                    .and_then(|s| s.try_into().ok())
                    .ok_or_else(|| truncated(origin, value_end, buf.len(), "YSVR numeric initial value"))?;
                if ty == 1 {
                    Init::Int(i64::from_le_bytes(arr))
                } else {
                    Init::Float(f64::from_le_bytes(arr))
                }
            }
            _ => {
                let body = at
                    .checked_add(2)
                    .ok_or_else(|| limit(origin, at as u64, "YSVR string initial value length"))?;
                if body > buf.len() {
                    return Err(truncated(origin, body, buf.len(), "YSVR string initial value length"));
                }
                let len = usize::from(u16_at(buf, at));
                let end = body
                    .checked_add(len)
                    .ok_or_else(|| limit(origin, body as u64, "YSVR string initial value"))?;
                if end > buf.len() {
                    return Err(truncated(origin, end, buf.len(), "YSVR string initial value"));
                }
                let content = buf[body..end].to_vec();
                at = end;
                Init::Str(content)
            }
        };
        decls.push(VarDecl {
            kind,
            flag: 0,
            file_id,
            slot,
            ty,
            dims: dim_sizes,
            init,
        });
    }
    Ok((decls, at))
}

fn limit(origin: &[u8], at: u64, what: &str) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(format!("{what} exceeds the representable range"))
}
