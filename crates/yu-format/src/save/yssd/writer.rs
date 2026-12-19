use yu_diag::Diag;

use crate::container::truncated;
use crate::container::u32_at;
use crate::save::yssd::DEFAULT_OFFSET_TABLE_LEN;
use crate::save::yssd::DEFAULT_TABLE_END;
use crate::save::yssd::MAGIC;

#[derive(Debug)]
pub struct YssdWriter {
    pub(super) blocks: Vec<(u32, Vec<u8>)>,
    pub(super) version: u32,
}

impl YssdWriter {
    #[must_use]
    pub fn new(version: u32) -> Self {
        Self {
            blocks: Vec::new(),
            version,
        }
    }

    pub fn set_block(&mut self, dno: u32, body: Vec<u8>) {
        debug_assert!(
            (1..=1024).contains(&dno),
            "DNO out of range (manual file/save.html: 1~1024)"
        );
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
        out.extend_from_slice(&self.version.to_le_bytes());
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

#[derive(Debug)]
pub struct YssdLegacyWriter {
    pub(super) version: u32,
    pub(super) blocks: std::collections::BTreeMap<u32, (u8, u8, u16, Vec<u8>)>,
}

impl YssdLegacyWriter {
    #[must_use]
    pub fn new(version: u32) -> Self {
        Self {
            version,
            blocks: Default::default(),
        }
    }

    pub fn set_block(&mut self, dno: u32, btype: u8, strict: u8, var_id: u16, raw: Vec<u8>) {
        self.blocks.insert(dno, (btype, strict, var_id, raw));
    }

    #[must_use]
    pub fn block_count(&self) -> usize {
        self.blocks.len()
    }

    #[must_use]
    pub fn build(self) -> Vec<u8> {
        let mut out = Vec::with_capacity(0x10 + self.blocks.len() * 16);
        out.extend_from_slice(&MAGIC);
        out.extend_from_slice(&self.version.to_le_bytes());
        out.extend_from_slice(&(self.blocks.len() as u32).to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        for (dno, (btype, strict, var_id, raw)) in self.blocks {
            out.extend_from_slice(&dno.to_le_bytes());
            out.push(btype);
            out.push(strict);
            out.extend_from_slice(&var_id.to_le_bytes());
            out.extend_from_slice(&raw);
        }
        out
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct YssdConfigPayload {
    pub section_a: Vec<u8>,
    pub section_b: Vec<u8>,
}

impl YssdConfigPayload {
    pub fn parse(raw: &[u8], origin: &[u8], dno: u32) -> Result<Self, Diag> {
        if raw.len() < 8 {
            return Err(truncated(
                origin,
                8,
                raw.len(),
                &format!("DNO={dno} config payload header"),
            ));
        }
        let (a_len, b_len) = (u32_at(raw, 0) as usize, u32_at(raw, 4) as usize);
        if a_len.saturating_add(b_len) > raw.len().saturating_sub(8) {
            return Err(truncated(
                origin,
                8 + a_len + b_len,
                raw.len(),
                &format!("DNO={dno} config payload segments (header says A={a_len} B={b_len})"),
            ));
        }
        Ok(Self {
            section_a: raw[8..8 + a_len].to_vec(),
            section_b: raw[8 + a_len..8 + a_len + b_len].to_vec(),
        })
    }

    #[must_use]
    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(8 + self.section_a.len() + self.section_b.len());
        out.extend_from_slice(&(self.section_a.len() as u32).to_le_bytes());
        out.extend_from_slice(&(self.section_b.len() as u32).to_le_bytes());
        out.extend_from_slice(&self.section_a);
        out.extend_from_slice(&self.section_b);
        out
    }
}
