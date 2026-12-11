use crate::code;
use crate::container::{read_header, truncated};
use yu_log::{Boundary, Diag};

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
                .at_data(origin, 0x0C)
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
    let mut at = 0x0Cusize;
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

#[cfg(test)]
mod tests {
    use super::*;

    fn header(count: u32) -> Vec<u8> {
        let mut buf = Vec::new();
        buf.extend_from_slice(b"YSTL");
        buf.extend_from_slice(&474u32.to_le_bytes());
        buf.extend_from_slice(&count.to_le_bytes());
        buf
    }

    #[test]
    fn old16_layout_parses_v474_shape() {
        let mut buf = header(2);
        for (idx, name, var, label) in [
            (
                0u32,
                &b"data\\script\\advlib\\adv.yst"[..],
                0x7bu32,
                0x63u32,
            ),
            (
                1,
                &b"data\\script\\advlib\\global.txt"[..],
                u32::MAX,
                u32::MAX,
            ),
        ] {
            buf.extend_from_slice(&idx.to_le_bytes());
            buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
            buf.extend_from_slice(name);
            buf.extend_from_slice(&0x01cd31e9u32.to_le_bytes());

            buf.extend_from_slice(&0xeef37accu32.to_le_bytes());

            buf.extend_from_slice(&var.to_le_bytes());
            buf.extend_from_slice(&label.to_le_bytes());
        }

        let list = ScriptList::parse(&buf, b"v474/yst_list.ybn").unwrap();
        assert_eq!(list.layout, YstlLayout::Old16);
        assert_eq!(list.entries.len(), 2);
        assert_eq!(list.entries[0].name, b"data\\script\\advlib\\adv.yst");
        assert_eq!(list.entries[0].var_count, 0x7b);
        assert_eq!(list.entries[0].label_count, 0x63);
        assert_eq!(list.entries[0].text_count, 0, "Old16 has no text_count field");
        assert!(!list.entries[1].has_script());
    }

    #[test]
    fn new20_layout_still_parses() {
        let mut buf = header(1);
        let name = b"data\\script\\eris\\es_button.yst";
        buf.extend_from_slice(&0u32.to_le_bytes());
        buf.extend_from_slice(&(name.len() as u32).to_le_bytes());
        buf.extend_from_slice(name);
        buf.extend_from_slice(&0x01dd5faeu32.to_le_bytes());
        buf.extend_from_slice(&0xdcd1564cu32.to_le_bytes());
        buf.extend_from_slice(&0x1cau32.to_le_bytes());
        buf.extend_from_slice(&0x88u32.to_le_bytes());
        buf.extend_from_slice(&7u32.to_le_bytes());

        let list = ScriptList::parse(&buf, b"v495/yst_list.ybn").unwrap();
        assert_eq!(list.layout, YstlLayout::New20);
        assert_eq!(list.entries[0].text_count, 7);
    }
}
