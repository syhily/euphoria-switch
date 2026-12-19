use std::path::Path;

use yu_diag::Diag;
use yu_model::event::LoadedBlock;
use yu_model::event::LoadedVar;
use yu_model::value::VarRef;

use crate::error;
use crate::error::code;
use crate::state::SaveState;
use crate::state::payload_to_snapshot;
use crate::state::space_for;

impl SaveState {
    pub fn load_block(&mut self, file: &str, dno: u32) -> Result<LoadedBlock, Diag> {
        self.load_calls += 1;
        let path = self.confined_path(file)?;
        let bytes = self.read_save_file(file, &path)?;
        self.decode_block(&bytes, file.as_bytes(), &format!("LOAD[FILE={file}"), dno)
    }

    pub fn load_block_mem(&mut self, slot: u32, dno: u32) -> Result<LoadedBlock, Diag> {
        self.load_calls += 1;
        let bytes = self.mem_slots.get(&slot).ok_or_else(|| {
            error::recoverable(
                code::MEM_MISSING,
                format!("LOAD[MEM={slot}] memory slot does not exist (SAVE[MEM={slot}] first)"),
            )
        })?;
        let origin = format!("mem[{slot}]");
        self.decode_block(bytes, origin.as_bytes(), &format!("LOAD[MEM={slot}"), dno)
    }

    pub(crate) fn read_save_file(&self, file: &str, path: &Path) -> Result<Vec<u8>, Diag> {
        match self.fs.read(path) {
            Ok(bytes) => Ok(bytes),
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => Err(error::recoverable(
                code::FILE_MISSING,
                format!("LOAD target does not exist: {file}"),
            )),
            Err(e) => Err(error::recoverable(
                code::FILE_READ,
                format!("LOAD read failed: {file}: {e}"),
            )),
        }
    }

    pub(crate) fn decode_block(
        &self,
        bytes: &[u8],
        origin: &[u8],
        source: &str,
        dno: u32,
    ) -> Result<LoadedBlock, Diag> {
        let save = yu_format::save::yssd::YssdSave::parse(bytes, origin)
            .map_err(|d| error::recoverable(code::CONTAINER, format!("{source}] {d}")))?;
        let Some(entry) = save.entry(dno) else {
            return Err(error::recoverable(
                code::FILE_MISSING,
                format!(
                    "{source}] DNO={dno} not in the container ({} blocks)",
                    save.entries.len()
                ),
            ));
        };
        match entry.btype {
            0 => {
                let raw = entry
                    .decompress(origin)
                    .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                let value = yu_format::save::yssd::YssdValue::parse(&raw, origin, dno)
                    .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                Ok(LoadedBlock {
                    vars: vec![LoadedVar {
                        var: None,
                        snap: payload_to_snapshot(&value, origin, dno)?,
                    }],
                })
            }
            2 => {
                let subs = yu_format::save::yssd::parse_multi_payload(&entry.compressed, origin, dno)
                    .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                let mut vars = Vec::with_capacity(subs.len());
                for sub in &subs {
                    let sraw = sub
                        .decompress(origin, dno)
                        .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                    let value = yu_format::save::yssd::YssdValue::parse(&sraw, origin, dno)
                        .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                    vars.push(LoadedVar {
                        var: Some(VarRef::new(space_for(value.ty), sub.var_id)),
                        snap: payload_to_snapshot(&value, origin, dno)?,
                    });
                }
                Ok(LoadedBlock { vars })
            }
            1 => Err(error::recoverable(
                code::COMMAND_UNIMPLEMENTED,
                format!("{source} DNO={dno}] config block (btype 1) is not interpreted (DIV-RT-012/B13)"),
            )),
            other => Err(error::recoverable(
                code::CONTAINER,
                format!("{source} DNO={dno}] unknown block type {other}"),
            )),
        }
    }

    pub fn load_image(&mut self, file: &str, dno: u32) -> Result<yu_model::event::CapturedImage, Diag> {
        self.load_calls += 1;
        let path = self.confined_path(file)?;
        let bytes = self.read_save_file(file, &path)?;
        self.decode_image(&bytes, file.as_bytes(), &format!("LOAD[FILE={file}"), dno)
    }

    pub fn load_image_mem(&mut self, slot: u32, dno: u32) -> Result<yu_model::event::CapturedImage, Diag> {
        self.load_calls += 1;
        let bytes = self.mem_slots.get(&slot).ok_or_else(|| {
            error::recoverable(
                code::MEM_MISSING,
                format!("LOAD[MEM={slot}] memory slot does not exist (SAVE[MEM={slot}] first)"),
            )
        })?;
        let origin = format!("mem[{slot}]");
        self.decode_image(bytes, origin.as_bytes(), &format!("LOAD[MEM={slot}"), dno)
    }

    pub(crate) fn decode_image(
        &self,
        bytes: &[u8],
        origin: &[u8],
        source: &str,
        dno: u32,
    ) -> Result<yu_model::event::CapturedImage, Diag> {
        let save = yu_format::save::yssd::YssdSave::parse(bytes, origin)
            .map_err(|d| error::recoverable(code::CONTAINER, format!("{source}] {d}")))?;
        let Some(entry) = save.entry(dno) else {
            return Err(error::recoverable(
                code::FILE_MISSING,
                format!("{source}] DNO={dno} not in the container"),
            ));
        };
        if entry.btype != 1 {
            return Err(error::recoverable(
                code::CONTAINER,
                format!("{source} DNO={dno}] is not an image block (btype={})", entry.btype),
            ));
        }
        let raw = entry
            .decompress(origin)
            .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
        crate::image_block::decode(&raw).map_err(|detail| {
            error::recoverable(
                code::IMAGE_SHAPE,
                format!("{source} DNO={dno}] image block parse failed: {detail}"),
            )
        })
    }
}
