use crate::save::yssd::DEFAULT_OFFSET_TABLE_LEN;
use crate::save::yssd::DEFAULT_TABLE_END;
use crate::save::yssd::MAGIC;
use crate::save::yssd::VERSION;

#[derive(Debug, Default)]
pub struct YssdWriter {
    pub(super) blocks: Vec<(u32, Vec<u8>)>,
}

impl YssdWriter {
    #[must_use]
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_block(&mut self, dno: u32, body: Vec<u8>) {
        debug_assert!((1..=1024).contains(&dno), "DNO out of range (1..=1024)");
        self.blocks.push((dno, body));
    }

    #[must_use]
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    #[must_use]
    pub fn build(self) -> Vec<u8> {
        let mut latest: std::collections::BTreeMap<u32, Vec<u8>> = Default::default();
        for (dno, body) in self.blocks {
            latest.insert(dno, body);
        }
        let mut out = Vec::with_capacity(DEFAULT_TABLE_END + latest.len() * 64);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&VERSION.to_le_bytes());
        out.extend_from_slice(&(latest.len() as u32).to_le_bytes());
        out.extend_from_slice(&DEFAULT_OFFSET_TABLE_LEN.to_le_bytes());
        let table_at = out.len();
        out.resize(table_at + DEFAULT_OFFSET_TABLE_LEN as usize * 4, 0);
        for (dno, body) in latest {
            let off = out.len() as u32;
            out.extend_from_slice(&dno.to_le_bytes());
            out.extend_from_slice(&body);
            let cell = table_at + (dno as usize - 1) * 4;
            out[cell..cell + 4].copy_from_slice(&off.to_le_bytes());
        }
        out
    }
}
