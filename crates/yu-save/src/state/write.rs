use std::collections::BTreeMap;

use yu_diag::Diag;

use crate::error;
use crate::error::code;
use crate::state::SaveState;
use crate::state::container_version_of;

impl SaveState {
    pub fn flush(&mut self, file: &str) -> Result<(), Diag> {
        if !self.writable {
            return Err(error::recoverable(
                code::WRITE_REFUSED,
                format!("SAVE[FILE={file}] rejected: the save root is read-only by construction"),
            ));
        }
        let path = self.confined_path(file)?;
        let target_version = self
            .fs
            .read_prefix(&path, 8)
            .ok()
            .and_then(|head| container_version_of(&head));
        let mut image_layout_diags: Vec<Diag> = Vec::new();
        let source = format!("SAVE[FILE={file}]");

        let mem_pack_block = if self.mem_pack_pending {
            self.packed_mem.clone()
        } else {
            None
        };
        let had_pack = mem_pack_block.is_some();
        if had_pack && !Self::is_player_save_name(file) {
            image_layout_diags.push(error::verbose(
                code::CONTAINER,
                format!(
                    "SAVE[FILE={file}] took the SAVE[MEM=99999] memory pack (the file name is not save*;\
                     official consumption timing was not verified per branch)"
                ),
            ));
        }

        let (target_layout, preserved) = match self.existing_blocks(&path) {
            Ok(preserved) => preserved,
            Err(d) => {
                image_layout_diags.push(d);
                (None, BTreeMap::new())
            }
        };
        let bytes = self.build_container(
            target_layout,
            target_version,
            &source,
            &mut image_layout_diags,
            preserved,
            mem_pack_block,
        )?;
        self.fs.write(&path, &bytes).map_err(|e| {
            error::recoverable(
                code::FILE_WRITE,
                format!("SAVE[FILE={file}] write failed: {e} (target {})", path.display()),
            )
        })?;
        if had_pack {
            self.mem_pack_pending = false;
            self.packed_mem = None;
        }

        self.reservations.clear();
        self.staged_dnos.clear();
        self.staged_blocks.clear();
        self.refresh_flushed_slot(&path, &bytes);
        for diag in image_layout_diags {
            self.push_diag(diag);
        }
        Ok(())
    }

    pub fn save_mem(&mut self, slot: u32) -> Result<(), Diag> {
        let mut diags = Vec::new();
        let (target_layout, preserved) = (None, BTreeMap::new());

        let mem_pack_block = if self.mem_pack_pending {
            self.packed_mem.clone()
        } else {
            None
        };
        let had_pack = mem_pack_block.is_some();
        let bytes = self.build_container(
            target_layout,
            None,
            &format!("SAVE[MEM={slot}]"),
            &mut diags,
            preserved,
            mem_pack_block,
        )?;
        self.mem_slots.insert(slot, bytes);
        if had_pack {
            self.mem_pack_pending = false;
            self.packed_mem = None;
        }

        self.reservations.clear();
        self.staged_dnos.clear();
        self.staged_blocks.clear();
        for diag in diags {
            self.push_diag(diag);
        }
        Ok(())
    }

    pub fn pack_mem(&mut self) -> Result<(), Diag> {
        let mut body = Vec::new();
        let mut packed_total: u32 = 0;
        let mut unpacked_total: u32 = 0;
        for slot in 0..500u32 {
            let raw = self.mem_slots.get(&slot).map(Vec::as_slice).unwrap_or(&[]);
            let raw_len = u32::try_from(raw.len()).map_err(|_| {
                error::fatal(
                    code::INTERNAL,
                    format!("SAVE[MEM=99999]: slot {slot} length {} exceeds u32", raw.len()),
                )
            })?;

            let compressed = if raw.is_empty() {
                Vec::new()
            } else {
                yu_format::save::yssd::zlib_compress_level1(raw)
            };
            let comp_len = u32::try_from(compressed.len()).map_err(|_| {
                error::fatal(
                    code::INTERNAL,
                    format!("SAVE[MEM=99999]: slot {slot} compressed length exceeds u32"),
                )
            })?;
            let add = |total: u32, n: u32| {
                total.checked_add(8 + n).ok_or_else(|| {
                    error::fatal(
                        code::INTERNAL,
                        "SAVE[MEM=99999]: packed total exceeds u32 (same shape as the official 32-bit header)",
                    )
                })
            };
            packed_total = add(packed_total, comp_len)?;
            unpacked_total = add(unpacked_total, raw_len)?;
            body.extend_from_slice(&raw_len.to_le_bytes());
            body.extend_from_slice(&comp_len.to_le_bytes());
            body.extend_from_slice(&compressed);
        }
        let mut out = Vec::with_capacity(12 + body.len());
        out.push(0);
        out.push(1);
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&packed_total.to_le_bytes());
        out.extend_from_slice(&unpacked_total.to_le_bytes());
        out.extend_from_slice(&body);
        self.packed_mem = Some(out);
        self.mem_pack_pending = true;

        if self.staged_blocks.remove(&1024) {
            self.push_diag(error::verbose(
                code::CONTAINER,
                "SAVE[MEM=99999] memory pack overwrites DNO=1024 reserved in the same window\
                 (official pack writes directly to the block buffer without duplicate checks)"
                    .to_string(),
            ));
        }

        self.reservations.remove(&1024);
        self.staged_dnos.insert(1024);
        Ok(())
    }

    #[must_use]
    pub fn packed_mem(&self) -> Option<&[u8]> {
        self.packed_mem.as_deref()
    }

    pub fn save_end(&mut self) {
        self.saveend_calls += 1;
        self.reservations.clear();
        self.staged_dnos.clear();
        self.staged_blocks.clear();

        self.mem_pack_pending = false;
        self.packed_mem = None;
    }
}
