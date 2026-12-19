use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;

use yu_diag::Diag;

use crate::error;
use crate::error::code;
use crate::fs::NativeSaveFs;
use crate::fs::SaveFsHandle;
use crate::state::MAX_DIAGS;
use crate::state::SaveSnapshot;
use crate::state::SaveState;
use crate::state::SlotFile;

impl SaveState {
    pub fn new(root: impl Into<PathBuf>, writable: bool) -> Self {
        Self::with_fs(root, writable, SaveFsHandle::new(NativeSaveFs))
    }

    pub fn with_fs(root: impl Into<PathBuf>, writable: bool, fs: SaveFsHandle) -> Self {
        Self {
            root: root.into(),
            fs,
            writable,
            slots: BTreeMap::new(),
            reservations: BTreeMap::new(),
            diags: std::collections::VecDeque::new(),
            diags_dropped: 0,
            save_calls: 0,
            load_calls: 0,
            saveend_calls: 0,
            fileact_calls: 0,
        }
    }

    pub fn fs(&self) -> &SaveFsHandle {
        &self.fs
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn writable(&self) -> bool {
        self.writable
    }

    pub fn slots(&self) -> impl Iterator<Item = &SlotFile> {
        self.slots.values()
    }

    pub fn reservations_len(&self) -> usize {
        self.reservations.len()
    }

    #[must_use]
    pub fn snapshot(&self) -> SaveSnapshot {
        SaveSnapshot {
            slots: self.slots.values().cloned().collect(),
            reservations: self.reservations.values().cloned().collect(),
            save_calls: self.save_calls,
            load_calls: self.load_calls,
            saveend_calls: self.saveend_calls,
            fileact_calls: self.fileact_calls,
        }
    }

    pub fn take_diags(&mut self) -> Vec<Diag> {
        std::mem::take(&mut self.diags).into_iter().collect()
    }

    pub fn diags_dropped(&self) -> u64 {
        self.diags_dropped
    }

    pub(crate) fn push_diag(&mut self, diag: Diag) {
        if self.diags.len() >= MAX_DIAGS {
            self.diags.pop_front();
            self.diags_dropped += 1;
        }
        self.diags.push_back(diag);
    }

    pub fn refresh_slots(&mut self) {
        self.slots.clear();
        let Ok(entries) = self.fs.list(&self.root) else {
            return;
        };
        for entry in entries {
            if entry.is_dir || !entry.name.ends_with(".sd") {
                continue;
            }
            let name = entry.name.clone();
            let path = self.root.join(&name);
            let Ok(bytes) = self.fs.read(&path) else {
                self.push_diag(error::recoverable(
                    code::FILE_READ,
                    format!("slot file unreadable: {name}"),
                ));
                continue;
            };
            self.record_slot(name, &bytes);
        }
    }

    pub(crate) fn refresh_flushed_slot(&mut self, path: &Path, bytes: &[u8]) {
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            self.refresh_slots();
            return;
        };
        if path.parent() != Some(self.root.as_path()) || !name.ends_with(".sd") {
            self.refresh_slots();
            return;
        }
        self.record_slot(name.to_string(), bytes);
    }

    fn record_slot(&mut self, name: String, bytes: &[u8]) {
        match yu_format::save::yssd::YssdSave::parse(bytes, name.as_bytes()) {
            Ok(save) => {
                self.slots.insert(
                    name.clone(),
                    SlotFile {
                        name,
                        size: bytes.len() as u64,
                        blocks: save.entries.len() as u32,
                    },
                );
            }
            Err(diag) => {
                self.slots.remove(&name);
                self.push_diag(error::recoverable(
                    code::CONTAINER,
                    format!("slot file parse failed: {name}: {diag}"),
                ));
            }
        }
    }
}
