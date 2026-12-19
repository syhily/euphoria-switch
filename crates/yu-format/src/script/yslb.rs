use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::read_build_header;
use crate::container::truncated;

pub const HASH_BLOCK_BYTES: usize = 0x400;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct LabelRecord {
    pub name: Vec<u8>,
    pub field_a: u32,
    pub field_b: u32,
    pub script_no: u16,
    pub field_d: u8,
    pub field_e: u8,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YslLabels {
    pub version: u32,
    pub hash_block: Box<[u8; HASH_BLOCK_BYTES]>,
    pub entries: Vec<LabelRecord>,
}

impl YslLabels {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let header = read_build_header(buf, origin, b"YSLB")?;
        let count = header.word08 as usize;
        let block_at = 0x0cusize;
        let records_at = block_at + HASH_BLOCK_BYTES;
        if records_at > buf.len() {
            return Err(truncated(origin, records_at, buf.len(), "YSLB index block"));
        }
        let mut hash_block = Box::new([0u8; HASH_BLOCK_BYTES]);
        hash_block.copy_from_slice(&buf[block_at..records_at]);
        let mut at = records_at;
        let mut entries = Vec::with_capacity(count.min(8192));
        for _ in 0..count {
            let name_len = *buf
                .get(at)
                .ok_or_else(|| truncated(origin, at.saturating_add(1), buf.len(), "YSLB name length"))?
                as usize;
            let name_at = at
                .checked_add(1)
                .ok_or_else(|| limit(origin, at as u64, "YSLB name start"))?;
            let tail_at = name_at
                .checked_add(name_len)
                .ok_or_else(|| limit(origin, name_at as u64, "YSLB name length"))?;
            let end = tail_at
                .checked_add(12)
                .ok_or_else(|| limit(origin, tail_at as u64, "YSLB record tail"))?;
            if end > buf.len() {
                return Err(truncated(origin, end, buf.len(), "YSLB record tail"));
            }
            let word = |i: usize| {
                u32::from_le_bytes([
                    buf[tail_at + i],
                    buf[tail_at + i + 1],
                    buf[tail_at + i + 2],
                    buf[tail_at + i + 3],
                ])
            };
            entries.push(LabelRecord {
                name: buf[name_at..tail_at].to_vec(),
                field_a: word(0),
                field_b: word(4),
                script_no: u16::from_le_bytes([buf[tail_at + 8], buf[tail_at + 9]]),
                field_d: buf[tail_at + 10],
                field_e: buf[tail_at + 11],
            });
            at = end;
        }
        Ok(Self {
            version: header.version,
            hash_block,
            entries,
        })
    }

    #[must_use]
    pub fn find(&self, name: &[u8]) -> Option<&LabelRecord> {
        self.entries.iter().find(|e| e.name == name)
    }
}

fn limit(origin: &[u8], at: u64, what: &str) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(format!("{what} exceeds the representable range"))
}
