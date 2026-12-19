use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::read_build_header;
use crate::container::truncated;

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
    pub entries: Vec<Entry>,
}

impl ScriptList {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let header = read_build_header(buf, origin, b"YSTL")?;
        let count = header.word08 as usize;
        let (entries, consumed) = parse_records(buf, count, origin)?;
        if buf[consumed..].iter().any(|&b| b != 0) {
            return Err(Diag::fatal(code::YSTL_FIELD, Boundary::Format)
                .at_data(origin, consumed as u64)
                .with_detail(format!(
                    "yst_list.ybn still has {} non-zero trailing bytes after {count} records",
                    buf.len() - consumed
                )));
        }
        Ok(Self {
            version: header.version,
            entries,
        })
    }
}

fn parse_records(buf: &[u8], count: usize, origin: &[u8]) -> Result<(Vec<Entry>, usize), Diag> {
    const TAIL_LEN: usize = 0x14;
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
        let name_len = u32::from_le_bytes([buf[at + 4], buf[at + 5], buf[at + 6], buf[at + 7]]) as usize;
        let name_at = at
            .checked_add(8)
            .ok_or_else(|| limit(origin, at as u64, "YSTL name start"))?;
        let tail_at = name_at
            .checked_add(name_len)
            .ok_or_else(|| limit(origin, name_at as u64, "YSTL name length"))?;
        let end = tail_at
            .checked_add(TAIL_LEN)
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
            text_count: word(16),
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
