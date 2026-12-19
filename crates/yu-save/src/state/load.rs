use std::path::Path;

use yu_diag::Diag;
use yu_model::event::VarSnapshot;

use crate::error;
use crate::error::code;
use crate::state::SaveState;
use crate::state::payload_to_snapshot;

impl SaveState {
    pub fn load_var(&mut self, file: &str, dno: u32) -> Result<VarSnapshot, Diag> {
        self.load_calls += 1;
        let path = self.confined_path(file)?;
        let bytes = self.read_save_file(file, &path)?;
        self.decode_var(&bytes, file.as_bytes(), &format!("LOAD[FILE={file}"), dno)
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

    pub(crate) fn decode_var(&self, bytes: &[u8], origin: &[u8], source: &str, dno: u32) -> Result<VarSnapshot, Diag> {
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
        if entry.btype != 0 {
            return Err(error::recoverable(
                code::CONTAINER,
                format!("{source} DNO={dno}] is not a variable block (btype={})", entry.btype),
            ));
        }
        let raw = entry
            .decompress(origin)
            .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
        let value = yu_format::save::yssd::YssdValue::parse(&raw, origin, dno)
            .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
        payload_to_snapshot(&value, origin, dno)
    }

    pub fn load_image(&mut self, file: &str, dno: u32) -> Result<yu_model::event::CapturedImage, Diag> {
        self.load_calls += 1;
        let path = self.confined_path(file)?;
        let bytes = self.read_save_file(file, &path)?;
        self.decode_image(&bytes, file.as_bytes(), &format!("LOAD[FILE={file}"), dno)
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
