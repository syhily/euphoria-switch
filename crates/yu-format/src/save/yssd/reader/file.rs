use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::read_header;
use crate::container::truncated;
use crate::container::u16_at;
use crate::container::u32_at;
use crate::save::yssd::MAGIC;
use crate::save::yssd::VERSION;
use crate::save::yssd::codec::limit;
use crate::save::yssd::reader::YssdEntry;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YssdSave {
    pub entries: Vec<YssdEntry>,
    pub(crate) index: std::collections::BTreeMap<u32, u16>,
}

impl YssdSave {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let header = read_header(buf, origin, &MAGIC)?;
        if header.version != VERSION {
            return Err(Diag::fatal(code::VERSION, Boundary::Format)
                .at_data(origin, 0x04)
                .with_detail(format!("YSSD version {:#x} != {VERSION:#x}", header.version)));
        }

        let capacity = header.word0c as usize;
        if capacity == 0 {
            return Err(Diag::fatal(code::COUNT, Boundary::Format)
                .at_data(origin, 0x0c)
                .with_detail("YSSD offset table capacity is zero"));
        }

        if capacity > usize::from(u16::MAX) + 1 {
            return Err(Diag::fatal(code::LIMIT, Boundary::Format)
                .at_data(origin, 0x0c)
                .with_detail(format!(
                    "YSSD offset table capacity {capacity:#x} exceeds the 16-bit block slot cap"
                )));
        }
        let table_end = capacity
            .checked_mul(4)
            .and_then(|bytes| 0x10usize.checked_add(bytes))
            .ok_or_else(|| {
                Diag::fatal(code::LIMIT, Boundary::Format)
                    .at_data(origin, 0x0c)
                    .with_detail(format!(
                        "YSSD offset table capacity {capacity:#x} overflows the table length"
                    ))
            })?;
        if buf.len() < table_end {
            return Err(truncated(origin, table_end, buf.len(), "YSSD header + offset table"));
        }
        let mut entries = Vec::new();
        let mut index: std::collections::BTreeMap<u32, u16> = Default::default();

        let block_count = header.word08 as usize;
        let mut at = table_end;
        for i in 0..block_count {
            let head_end = at
                .checked_add(0x10)
                .ok_or_else(|| limit(origin, at as u64, "YSSD block header"))?;
            if head_end > buf.len() {
                return Err(truncated(origin, head_end, buf.len(), "YSSD block header"));
            }
            let dno = u32_at(buf, at);
            let slot = usize::try_from(dno)
                .ok()
                .and_then(|d| d.checked_sub(1))
                .filter(|&d| d < capacity)
                .ok_or_else(|| {
                    Diag::fatal(code::COUNT, Boundary::Format)
                        .at_data(origin, at as u64)
                        .with_detail(format!("YSSD block {i} has DNO={dno} outside 1..={capacity}"))
                })?;
            if index.contains_key(&dno) {
                return Err(Diag::fatal(code::COUNT, Boundary::Format)
                    .at_data(origin, at as u64)
                    .with_detail(format!("YSSD block {i}: duplicate DNO={dno}")));
            }

            let table_off = u32_at(buf, 0x10 + slot * 4) as usize;
            if table_off != at {
                return Err(Diag::fatal(code::COUNT, Boundary::Format)
                    .at_data(origin, (0x10 + slot * 4) as u64)
                    .with_detail(format!(
                        "YSSD block number disagrees with the offset table: DNO={dno} table entry={table_off:#x}, actual block offset={at:#x}"
                    )));
            }
            let clen = u32_at(buf, at + 8) as usize;
            let payload_at = at + 0x10;
            let end = payload_at
                .checked_add(clen)
                .ok_or_else(|| limit(origin, payload_at as u64, "YSSD block payload"))?;
            if end > buf.len() {
                return Err(truncated(origin, end, buf.len(), "YSSD block payload"));
            }
            index.insert(dno, entries.len() as u16);
            entries.push(YssdEntry {
                dno,
                btype: buf[at + 4],
                strict: buf[at + 5],
                var_id: u16_at(buf, at + 6),
                ulen: u32_at(buf, at + 12),
                compressed: buf[payload_at..end].to_vec(),
                raw: None,
            });
            at = end;
        }

        if buf[at..].iter().any(|&b| b != 0) {
            return Err(Diag::fatal(code::COUNT, Boundary::Format)
                .at_data(origin, at as u64)
                .with_detail(format!(
                    "{} non-zero trailing bytes after the YSSD block region (block count {block_count})",
                    buf.len() - at
                )));
        }
        Ok(Self { entries, index })
    }

    #[must_use]
    pub fn entry(&self, dno: u32) -> Option<&YssdEntry> {
        self.index
            .get(&dno)
            .copied()
            .and_then(|i| self.entries.get(usize::from(i)))
    }
}
