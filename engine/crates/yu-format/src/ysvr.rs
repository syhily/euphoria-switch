use crate::code;
use crate::container::{read_header, truncated, u16_at};
use yu_log::{Boundary, Diag};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YsvLayout {
    WithFlag,

    NoFlag,
}

impl YsvLayout {
    fn header_len(self) -> usize {
        match self {
            YsvLayout::WithFlag => 8,
            YsvLayout::NoFlag => 7,
        }
    }

    fn field_offsets(self) -> (usize, usize, usize) {
        match self {
            YsvLayout::WithFlag => (2, 4, 6),
            YsvLayout::NoFlag => (1, 3, 5),
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            YsvLayout::WithFlag => "with-flag",
            YsvLayout::NoFlag => "no-flag",
        }
    }
}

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

    pub layout: YsvLayout,

    pub decls: Vec<VarDecl>,
}

impl VarDecls {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let header = read_header(buf, origin, b"YSVR")?;
        let count = u16_at(buf, 8) as usize;

        let mut first_error: Option<Diag> = None;
        for layout in [YsvLayout::WithFlag, YsvLayout::NoFlag] {
            match parse_records(buf, count, origin, layout) {
                Ok((decls, consumed)) => {
                    if buf[consumed..].iter().all(|&b| b == 0) {
                        return Ok(Self {
                            version: header.version,
                            layout,
                            decls,
                        });
                    }
                    if first_error.is_none() {
                        first_error = Some(
                            Diag::fatal(code::YSV_FIELD, Boundary::Format)
                                .at_data(origin, consumed as u64)
                                .with_detail(format!(
                                    "{} layout still has {} non-zero trailing bytes after {count} records",
                                    layout.as_str(),
                                    buf.len() - consumed
                                )),
                        );
                    }
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
            }
        }
        Err(first_error.unwrap_or_else(|| {
            Diag::fatal(code::YSV_FIELD, Boundary::Format)
                .at_data(origin, 0x0a)
                .with_detail("no structurally consistent record layout for ysv.ybn")
        }))
    }

    pub fn loaded_at_init(&self) -> impl Iterator<Item = &VarDecl> {
        self.decls.iter().filter(|d| matches!(d.kind, 1 | 3))
    }

    pub fn loaded_for_script(&self, file_id: u16) -> impl Iterator<Item = &VarDecl> {
        self.decls
            .iter()
            .filter(move |d| d.kind == 2 && d.file_id == file_id)
    }
}

fn parse_records(
    buf: &[u8],
    count: usize,
    origin: &[u8],
    layout: YsvLayout,
) -> Result<(Vec<VarDecl>, usize), Diag> {
    let head_len = layout.header_len();
    let (fid_off, slot_off, ty_off) = layout.field_offsets();
    let mut at = 0x0ausize;
    let mut decls = Vec::with_capacity(count.min(8192));
    for _ in 0..count {
        let head_end = at
            .checked_add(head_len)
            .ok_or_else(|| limit(origin, at as u64, "YSVR record header"))?;
        if head_end > buf.len() {
            return Err(truncated(origin, head_end, buf.len(), "YSVR record header"));
        }
        let kind = buf[at];
        let flag = if layout == YsvLayout::WithFlag {
            buf[at + 1]
        } else {
            0
        };
        let file_id = u16_at(buf, at + fid_off);
        let slot = u16_at(buf, at + slot_off);
        let ty = buf[at + ty_off];
        let dims = usize::from(buf[at + ty_off + 1]);
        if !(1..=3).contains(&kind) {
            return Err(Diag::fatal(code::YSV_FIELD, Boundary::Format)
                .at_data(origin, at as u64)
                .with_detail(format!(
                    "invalid variable kind byte: {kind} ({} layout)",
                    layout.as_str()
                )));
        }
        if !(0..=3).contains(&ty) {
            return Err(Diag::fatal(code::YSV_FIELD, Boundary::Format)
                .at_data(origin, (at + ty_off) as u64)
                .with_detail(format!(
                    "invalid variable type byte: {ty} ({} layout)",
                    layout.as_str()
                )));
        }
        at = head_end;
        let mut dim_sizes = Vec::with_capacity(dims);
        for _ in 0..dims {
            let dim_end = at
                .checked_add(4)
                .ok_or_else(|| limit(origin, at as u64, "YSVR dimension table"))?;
            if dim_end > buf.len() {
                return Err(truncated(
                    origin,
                    dim_end,
                    buf.len(),
                    "YSVR dimension table",
                ));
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
                    return Err(truncated(
                        origin,
                        value_end,
                        buf.len(),
                        "YSVR numeric initial value",
                    ));
                }
                let raw = &buf[at..value_end];
                at = value_end;
                if ty == 1 {
                    Init::Int(i64::from_le_bytes(raw.try_into().unwrap()))
                } else {
                    Init::Float(f64::from_le_bytes(raw.try_into().unwrap()))
                }
            }
            _ => {
                let body = at
                    .checked_add(2)
                    .ok_or_else(|| limit(origin, at as u64, "YSVR string initial value length"))?;
                if body > buf.len() {
                    return Err(truncated(
                        origin,
                        body,
                        buf.len(),
                        "YSVR string initial value length",
                    ));
                }
                let len = usize::from(u16_at(buf, at));
                let end = body
                    .checked_add(len)
                    .ok_or_else(|| limit(origin, body as u64, "YSVR string initial value"))?;
                if end > buf.len() {
                    return Err(truncated(
                        origin,
                        end,
                        buf.len(),
                        "YSVR string initial value",
                    ));
                }
                let content = buf[body..end].to_vec();
                at = end;
                Init::Str(content)
            }
        };
        decls.push(VarDecl {
            kind,
            flag,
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn no_flag_layout_parses_v474_shape() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"YSVR");
        buf.extend_from_slice(&474u32.to_le_bytes());
        buf.extend_from_slice(&2u16.to_le_bytes());

        buf.extend_from_slice(&[1]);
        buf.extend_from_slice(&0u16.to_le_bytes());
        buf.extend_from_slice(&10u16.to_le_bytes());
        buf.extend_from_slice(&[1, 0]);
        buf.extend_from_slice(&400i64.to_le_bytes());

        buf.extend_from_slice(&[2]);
        buf.extend_from_slice(&7u16.to_le_bytes());
        buf.extend_from_slice(&11u16.to_le_bytes());
        buf.extend_from_slice(&[3, 1]);
        buf.extend_from_slice(&5u32.to_le_bytes());
        buf.extend_from_slice(&3u16.to_le_bytes());
        buf.extend_from_slice(b"abc");

        let decls = VarDecls::parse(&buf, b"v474/ysv.ybn").unwrap();
        assert_eq!(decls.version, 474);
        assert_eq!(decls.layout, YsvLayout::NoFlag);
        assert_eq!(decls.decls.len(), 2);
        assert_eq!(
            decls.decls[0].flag, 0,
            "the no-flag layout always has flag 0"
        );
        assert_eq!(decls.decls[0].slot, 10);
        assert_eq!(decls.decls[0].init, Init::Int(400));
        assert_eq!(decls.decls[1].file_id, 7);
        assert_eq!(decls.decls[1].dims, vec![5]);
        assert_eq!(decls.decls[1].init, Init::Str(b"abc".to_vec()));
    }

    #[test]
    fn with_flag_layout_still_parses() {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"YSVR");
        buf.extend_from_slice(&495u32.to_le_bytes());
        buf.extend_from_slice(&1u16.to_le_bytes());
        buf.extend_from_slice(&[1, 2]);

        buf.extend_from_slice(&0u16.to_le_bytes());

        buf.extend_from_slice(&3u16.to_le_bytes());

        buf.extend_from_slice(&[1, 0]);

        buf.extend_from_slice(&9i64.to_le_bytes());

        let decls = VarDecls::parse(&buf, b"v495/ysv.ybn").unwrap();
        assert_eq!(decls.layout, YsvLayout::WithFlag);
        assert_eq!(decls.decls[0].flag, 2);
        assert_eq!(decls.decls[0].init, Init::Int(9));
    }
}
