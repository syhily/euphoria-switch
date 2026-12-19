use std::collections::BTreeMap;
use std::path::Path;

use yu_diag::Diag;

use crate::error;
use crate::error::code;
use crate::state::MAX_MEM_SLOT_BYTES;
use crate::state::PreservedBlock;
use crate::state::SaveState;

impl SaveState {
    pub fn load_mem_pack(&mut self, file: &str) -> Result<(), Diag> {
        self.load_calls += 1;
        let path = self.confined_path(file)?;
        let bytes = self.read_save_file(file, &path)?;
        let save = yu_format::save::yssd::YssdSave::parse(&bytes, file.as_bytes())
            .map_err(|d| error::recoverable(code::CONTAINER, format!("LOAD[FILE={file}] {d}")))?;
        let Some(entry) = save.entry(1024) else {
            return Err(error::recoverable(
                code::FILE_MISSING,
                format!("LOAD[FILE={file} DNO=1024] not in the container"),
            ));
        };
        if entry.btype != 0 || entry.strict != 1 || entry.var_id != 0 {
            return Err(error::recoverable(
                code::CONTAINER,
                format!(
                    "LOAD[FILE={file} DNO=1024] block header is not 0/1/0: btype={} strict={} var={}",
                    entry.btype, entry.strict, entry.var_id
                ),
            ));
        }
        let payload = entry.compressed.as_slice();
        let mut off = 0usize;
        let mut packed_total = 0u64;
        let mut unpacked_total = 0u64;
        let mut slots = BTreeMap::new();
        for slot in 0..500u32 {
            let Some(head) = payload.get(off..off + 8) else {
                return Err(error::recoverable(
                    code::CONTAINER,
                    format!("LOAD[FILE={file} DNO=1024] slot {slot} header out of bounds (off={off})"),
                ));
            };
            let raw_len = u32::from_le_bytes([head[0], head[1], head[2], head[3]]);
            let comp_len = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
            off += 8;
            packed_total += 8 + u64::from(comp_len);
            unpacked_total += 8 + u64::from(raw_len);
            if raw_len == 0 {
                if comp_len != 0 {
                    return Err(error::recoverable(
                        code::CONTAINER,
                        format!("LOAD[FILE={file} DNO=1024] slot {slot} raw_len=0 but comp_len={comp_len}"),
                    ));
                }
                continue;
            }
            if raw_len > MAX_MEM_SLOT_BYTES {
                return Err(error::recoverable(
                    code::CONTAINER,
                    format!(
                        "LOAD[FILE={file} DNO=1024] slot {slot} raw_len={raw_len} exceeds the cap \
                         {MAX_MEM_SLOT_BYTES}"
                    ),
                ));
            }
            let comp_len = usize::try_from(comp_len).map_err(|_| {
                error::recoverable(
                    code::CONTAINER,
                    format!("LOAD[FILE={file} DNO=1024] slot {slot} compressed length exceeds usize"),
                )
            })?;
            let Some(comp) = payload.get(off..off + comp_len) else {
                return Err(error::recoverable(
                    code::CONTAINER,
                    format!(
                        "LOAD[FILE={file} DNO=1024] slot {slot} compressed data out of bounds (off={off}, len={comp_len})"
                    ),
                ));
            };
            off += comp_len;
            let raw = yu_format::save::yssd::zlib_decompress(comp, raw_len, file.as_bytes(), 1024).map_err(|d| {
                error::recoverable(code::CONTAINER, format!("LOAD[FILE={file} DNO=1024] slot {slot}: {d}"))
            })?;
            slots.insert(slot, raw);
        }
        if off != payload.len() || packed_total != payload.len() as u64 {
            return Err(error::recoverable(
                code::CONTAINER,
                format!(
                    "LOAD[FILE={file} DNO=1024] slot region length mismatch: consumed {off}/{}",
                    payload.len()
                ),
            ));
        }
        if u64::from(entry.ulen) != unpacked_total {
            return Err(error::recoverable(
                code::CONTAINER,
                format!(
                    "LOAD[FILE={file} DNO=1024] block header ulen={} disagrees with the slot-header total {unpacked_total}",
                    entry.ulen
                ),
            ));
        }

        self.mem_slots.retain(|slot, _| *slot >= 500);
        self.mem_slots.extend(slots);
        Ok(())
    }

    pub(crate) fn existing_blocks(
        &self,
        path: &Path,
    ) -> Result<(Option<yu_format::save::yssd::YssdLayout>, BTreeMap<u32, PreservedBlock>), Diag> {
        let bytes = match self.fs.read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok((None, BTreeMap::new())),
            Err(e) => {
                return Err(error::recoverable(
                    code::FILE_READ,
                    format!(
                        "SAVE[FILE] failed to read the existing container; refusing to overwrite (target {}): {e}",
                        path.display()
                    ),
                ));
            }
        };
        let save = yu_format::save::yssd::YssdSave::parse(&bytes, b"existing").map_err(|d| {
            error::recoverable(
                code::CONTAINER,
                format!(
                    "SAVE[FILE] existing container parse failed; refusing to overwrite (target {}): {d}",
                    path.display()
                ),
            )
        })?;
        let blocks = save
            .entries
            .iter()
            .map(|entry| {
                let block = match &entry.raw {
                    Some(raw) => PreservedBlock::Legacy {
                        btype: entry.btype,
                        strict: entry.strict,
                        var_id: entry.var_id,
                        raw: raw.clone(),
                    },
                    None => {
                        let mut body = Vec::with_capacity(12 + entry.compressed.len());
                        body.push(entry.btype);
                        body.push(entry.strict);
                        body.extend_from_slice(&entry.var_id.to_le_bytes());
                        body.extend_from_slice(
                            &u32::try_from(entry.compressed.len()).unwrap_or(u32::MAX).to_le_bytes(),
                        );
                        body.extend_from_slice(&entry.ulen.to_le_bytes());
                        body.extend_from_slice(&entry.compressed);
                        PreservedBlock::Modern(body)
                    }
                };
                (entry.dno, block)
            })
            .collect();
        Ok((Some(save.layout), blocks))
    }
}
