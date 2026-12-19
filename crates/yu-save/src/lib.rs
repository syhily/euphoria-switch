#![forbid(unsafe_code)]
#![allow(clippy::result_large_err)]

pub mod error;
pub mod fs;
pub mod host;
pub mod image_block;
pub mod profile;
pub mod state;

pub use fs::FsEntry;
pub use fs::NativeSaveFs;
pub use fs::SaveFs;
pub use fs::SaveFsHandle;
pub use host::SaveHost;
pub use profile::Btype0VarId;
pub use profile::SaveProfile;
pub use state::ReservedFact;
pub use state::SaveSnapshot;
pub use state::SaveState;
pub use state::SlotFile;

pub fn ensure_save_root(dir: &std::path::Path) -> Result<(), String> {
    ensure_save_root_with(dir, &NativeSaveFs)
}

pub fn ensure_save_root_with(dir: &std::path::Path, fs: &dyn SaveFs) -> Result<(), String> {
    fs.create_dir_all(dir)
        .map_err(|e| format!("create_dir_all({}) failed: {e}", dir.display()))
}
