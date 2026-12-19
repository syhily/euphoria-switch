use std::collections::BTreeMap;
use std::path::Path;

use yu_diag::Diag;

use crate::error;
use crate::error::code;
use crate::state::MAX_SAVE_DNO;
use crate::state::ReservedFact;
use crate::state::SaveState;
use crate::state::snapshot_payload;

impl SaveState {
    pub(super) fn build_container(&self, preserved: BTreeMap<u32, Vec<u8>>) -> Result<Vec<u8>, Diag> {
        let mut writer = yu_format::save::yssd::YssdWriter::new();

        for (dno, body) in preserved {
            writer.set_block(dno, body);
        }
        for (dno, fact) in &self.reservations {
            match fact {
                ReservedFact::Variable { snap, .. } => {
                    let payload = snapshot_payload(snap);
                    writer.set_block(
                        *dno,
                        yu_format::save::yssd::encode_block_body(0, 1, 0, &payload.to_bytes()),
                    );
                }
                ReservedFact::Image { image, .. } => {
                    let raw = crate::image_block::encode(image);
                    writer.set_block(*dno, yu_format::save::yssd::encode_block_body(1, 1, 0, &raw));
                }
            }
        }
        Ok(writer.build())
    }

    pub(super) fn existing_blocks(&self, path: &Path) -> Result<BTreeMap<u32, Vec<u8>>, Diag> {
        let bytes = match self.fs.read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(BTreeMap::new()),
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
                let mut body = Vec::with_capacity(12 + entry.compressed.len());
                body.push(entry.btype);
                body.push(entry.strict);
                body.extend_from_slice(&entry.var_id.to_le_bytes());
                body.extend_from_slice(&u32::try_from(entry.compressed.len()).unwrap_or(u32::MAX).to_le_bytes());
                body.extend_from_slice(&entry.ulen.to_le_bytes());
                body.extend_from_slice(&entry.compressed);
                (entry.dno, body)
            })
            .collect();
        Ok(blocks)
    }

    pub(super) fn check_reservable_dno(&self, dno: u32) -> Result<(), Diag> {
        if !(1..=MAX_SAVE_DNO).contains(&dno) {
            return Err(error::recoverable(
                code::ARG_RANGE,
                format!("SAVE DNO={dno} out of range (1..={MAX_SAVE_DNO})"),
            ));
        }
        if self.reservations.contains_key(&dno) {
            return Err(error::recoverable(
                code::ARG_RANGE,
                format!("SAVE DNO={dno} is reserved twice in the same flush window"),
            ));
        }
        Ok(())
    }
}
