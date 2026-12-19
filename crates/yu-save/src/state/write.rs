use yu_diag::Diag;

use crate::error;
use crate::error::code;
use crate::state::SaveState;

impl SaveState {
    pub fn flush(&mut self, file: &str) -> Result<(), Diag> {
        if !self.writable {
            return Err(error::recoverable(
                code::WRITE_REFUSED,
                format!("SAVE[FILE={file}] rejected: the save root is read-only by construction"),
            ));
        }
        let path = self.confined_path(file)?;
        let preserved = self.existing_blocks(&path)?;
        let bytes = self.build_container(preserved)?;
        self.fs.write(&path, &bytes).map_err(|e| {
            error::recoverable(
                code::FILE_WRITE,
                format!("SAVE[FILE={file}] write failed: {e} (target {})", path.display()),
            )
        })?;

        self.reservations.clear();
        self.refresh_flushed_slot(&path, &bytes);
        Ok(())
    }

    pub fn save_end(&mut self) {
        self.saveend_calls += 1;
        self.reservations.clear();
    }
}
