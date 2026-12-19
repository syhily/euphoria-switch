use yu_diag::Boundary;
use yu_diag::Diag;

use crate::code;
use crate::container::find_nul;
use crate::container::read_header;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub id: u32,

    pub name: Vec<u8>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YserTable {
    pub entries: Vec<Entry>,
}

impl YserTable {
    pub fn parse(buf: &[u8], origin: &[u8]) -> Result<Self, Diag> {
        let header = read_header(buf, origin, b"YSER")?;
        let count = header.word08 as usize;
        let mut at = 0x10usize;
        let mut entries = Vec::with_capacity(count.min(4096));
        for _ in 0..count {
            let name_at = at
                .checked_add(4)
                .ok_or_else(|| limit(origin, at as u64, "YSER record header"))?;
            if name_at > buf.len() {
                return Err(crate::container::truncated(
                    origin,
                    name_at,
                    buf.len(),
                    "YSER record header",
                ));
            }
            let id = crate::container::u32_at(buf, at);
            let end = find_nul(buf, name_at, origin, "YSER name")?;
            entries.push(Entry {
                id,
                name: buf[name_at..end].to_vec(),
            });
            at = end
                .checked_add(1)
                .ok_or_else(|| limit(origin, end as u64, "YSER record stride"))?;
        }
        Ok(Self { entries })
    }
}

fn limit(origin: &[u8], at: u64, what: &str) -> Diag {
    Diag::fatal(code::LIMIT, Boundary::Format)
        .at_data(origin, at)
        .with_detail(format!("{what} exceeds the representable range"))
}
