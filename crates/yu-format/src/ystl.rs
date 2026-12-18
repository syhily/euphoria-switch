use crate::code;
use crate::container::{read_header, truncated};
use yu_diag::{Boundary, Diag};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum YstlLayout {
    Old16,

    New20,
}

impl YstlLayout {
    fn tail_len(self) -> usize {
        match self {
            YstlLayout::Old16 => 0x10,
            YstlLayout::New20 => 0x14,
        }
    }

    pub fn as_str(self) -> &'static str {
        match self {
            YstlLayout::Old16 => "old16",
            YstlLayout::New20 => "new20",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub index: u32,

    pub name: Vec<u8>,

    pub file_time: u64,

    pub var_count: u32,

    pub label_count: u32,

    pub text_count: u32,
}

impl Entry {
    #[must_use]
    pub fn has_script(&self) -> bool {
        self.var_count != u32::MAX && self.label_count != u32::MAX
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ScriptList {
    pub version: u32,

    pub layout: YstlLayout,

    pub entries: Vec<Entry>,
}

impl ScriptList {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let header = read_header(buf, origin, b"YSTL")?;
        let count = header.word08 as usize;

        let mut first_error: Option<Diag> = None;
        for layout in [YstlLayout::New20, YstlLayout::Old16] {
            match parse_records(buf, count, origin, layout) {
                Ok((entries, consumed)) => {
                    if buf[consumed..].iter().all(|&b| b == 0) {
                        return Ok(Self {
                            version: header.version,
                            layout,
                            entries,
                        });
                    }
                    if first_error.is_none() {
                        first_error = Some(
                            Diag::fatal(code::YSTL_FIELD, Boundary::Format)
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
            Diag::fatal(code::YSTL_FIELD, Boundary::Format)
                .at_data(origin, 0x0c)
                .with_detail("no structurally consistent record-tail layout for yst_list.ybn")
        }))
    }
}

fn parse_records(
    buf: &[u8],
    count: usize,
    origin: &[u8],
    layout: YstlLayout,
) -> Result<(Vec<Entry>, usize), Diag> {
    let tail_len = layout.tail_len();
    let mut at = 0x0cusize;
    let mut entries = Vec::with_capacity(count.min(4096));
    for _ in 0..count {
        let rec_end = at
            .checked_add(8)
            .ok_or_else(|| limit(origin, at as u64, "YSTL record header"))?;
        if rec_end > buf.len() {
            return Err(truncated(origin, rec_end, buf.len(), "YSTL record header"));
        }
        let index = u32::from_le_bytes([buf[at], buf[at + 1], buf[at + 2], buf[at + 3]]);
        let name_len =
            u32::from_le_bytes([buf[at + 4], buf[at + 5], buf[at + 6], buf[at + 7]]) as usize;
        let name_at = at
            .checked_add(8)
            .ok_or_else(|| limit(origin, at as u64, "YSTL name start"))?;
        let tail_at = name_at
            .checked_add(name_len)
            .ok_or_else(|| limit(origin, name_at as u64, "YSTL name length"))?;
        let end = tail_at
            .checked_add(tail_len)
            .ok_or_else(|| limit(origin, tail_at as u64, "YSTL record tail"))?;
        if end > buf.len() {
            return Err(truncated(origin, end, buf.len(), "YSTL record tail"));
        }
        let tail = &buf[tail_at..end];
        let word = |i: usize| u32::from_le_bytes([tail[i], tail[i + 1], tail[i + 2], tail[i + 3]]);
        entries.push(Entry {
            index,
            name: buf[name_at..tail_at].to_vec(),
            file_time: ((word(0) as u64) << 32) | word(4) as u64,
            var_count: word(8),
            label_count: word(12),
            text_count: if layout == YstlLayout::New20 {
                word(16)
            } else {
                0
            },
        });
        at = end;
    }
    Ok((entries, at))
}

fn limit(origin: &[u8], at: u64, what: &str) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(format!("{what} exceeds the representable range"))
}
