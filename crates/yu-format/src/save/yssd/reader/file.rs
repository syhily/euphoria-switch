use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::read_header;
use crate::container::truncated;
use crate::container::u16_at;
use crate::container::u32_at;
use crate::save::yssd::MAGIC;
use crate::save::yssd::YssdLayout;
use crate::save::yssd::codec::limit;
use crate::save::yssd::reader::YssdEntry;
use crate::save::yssd::reader::legacy_image_end;
use crate::save::yssd::reader::legacy_value_end;
use crate::save::yssd::value::YssdValue;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YssdSave {
    pub version: u32,
    pub layout: YssdLayout,
    pub entries: Vec<YssdEntry>,
    pub(crate) index: std::collections::BTreeMap<u32, u16>,
}

impl YssdSave {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let header = read_header(buf, origin, &MAGIC)?;

        let capacity = header.word0c as usize;
        if capacity == 0 {
            return Self::parse_legacy(&header, buf, origin);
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
        Ok(Self {
            version: header.version,
            layout: YssdLayout::Modern,
            entries,
            index,
        })
    }

    pub(crate) fn parse_legacy(header: &crate::container::Header, buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let count = header.word08 as usize;
        let mut entries = Vec::with_capacity(count);
        let mut index: std::collections::BTreeMap<u32, u16> = Default::default();
        let mut at = 0x10usize;
        let mut prev_dno = 0u32;
        for i in 0..count {
            let head_end = at
                .checked_add(8)
                .ok_or_else(|| limit(origin, at as u64, "YSSD legacy record header"))?;
            if head_end > buf.len() {
                return Err(truncated(origin, head_end, buf.len(), "YSSD legacy record header"));
            }
            let dno = u32_at(buf, at);

            if dno == 0 || dno <= prev_dno {
                return Err(Diag::fatal(code::COUNT, Boundary::Format)
                    .at_data(origin, at as u64)
                    .with_detail(format!(
                        "YSSD legacy record {i}: id={dno} not ascending (previous {prev_dno})"
                    )));
            }
            prev_dno = dno;
            let btype = buf[at + 4];
            let strict = buf[at + 5];
            let var_id = u16_at(buf, at + 6);
            let payload_at = at + 8;

            let raw_end = match btype {
                0 => legacy_value_end(buf, payload_at, origin, dno)?,
                1 => legacy_image_end(buf, payload_at, origin, dno)?,
                other => {
                    return Err(Diag::fatal(code::LIMIT, Boundary::Format)
                        .at_data(origin, payload_at as u64)
                        .with_detail(format!(
                            "YSSD legacy record DNO={dno}: btype={other} payload length rule is not evidenced"
                        )));
                }
            };
            let raw = buf[payload_at..raw_end].to_vec();

            if btype == 0 {
                YssdValue::parse(&raw, origin, dno)?;
            }
            index.insert(dno, entries.len() as u16);
            entries.push(YssdEntry {
                dno,
                btype,
                strict,
                var_id,
                ulen: raw.len() as u32,
                compressed: Vec::new(),
                raw: Some(raw),
            });
            at = raw_end;
        }

        if buf[at..].iter().any(|&b| b != 0) {
            return Err(Diag::fatal(code::COUNT, Boundary::Format)
                .at_data(origin, at as u64)
                .with_detail(format!(
                    "{} non-zero trailing bytes after the YSSD legacy record region (record count {count})",
                    buf.len() - at
                )));
        }
        Ok(Self {
            version: header.version,
            layout: YssdLayout::Legacy,
            entries,
            index,
        })
    }

    #[must_use]
    pub fn entry(&self, dno: u32) -> Option<&YssdEntry> {
        self.index
            .get(&dno)
            .copied()
            .and_then(|i| self.entries.get(usize::from(i)))
    }
}
