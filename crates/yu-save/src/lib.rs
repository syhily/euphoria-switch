#![cfg_attr(not(target_os = "horizon"), forbid(unsafe_code))]
#![deny(clippy::unwrap_used, clippy::expect_used)]
pub mod error;
pub mod fs;
#[cfg(target_os = "horizon")]
mod horizon;
mod host;
pub mod image_block;
pub mod state;

pub use fs::FsEntry;
pub use fs::NativeSaveFs;
pub use fs::SaveFs;
pub use fs::SaveFsHandle;
pub use fs::migrate_missing_save_files;
#[cfg(target_os = "horizon")]
pub use horizon::SystemSave;
pub use host::SaveHost;
pub use state::ReservedFact;
pub use state::SaveSnapshot;
pub use state::SaveState;
pub use state::SlotFile;

pub fn ensure_save_root(dir: &std::path::Path, fs: &dyn SaveFs) -> Result<(), String> {
    fs.create_dir_all(dir)
        .map_err(|e| format!("create_dir_all({}) failed: {e}", dir.display()))
}
