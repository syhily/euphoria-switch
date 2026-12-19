use std::collections::BTreeMap;
use std::collections::BTreeSet;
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
use crate::state::elect_version;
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
            container_version: None,
            learned_version: None,
            learned_layout: None,
            container_layout: None,
            learned_image_layout: None,
            learned_btype0_var_id: None,
            block_codec: None,
            image_layout_override: None,
            duplicate_dno_error: false,
            reservations: BTreeMap::new(),
            staged_dnos: BTreeSet::new(),
            staged_blocks: BTreeSet::new(),
            mem_slots: BTreeMap::new(),
            packed_mem: None,
            mem_pack_pending: false,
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
    pub fn mem_slots_len(&self) -> usize {
        self.mem_slots.len()
    }

    #[must_use]
    pub fn mem_slot(&self, slot: u32) -> Option<&[u8]> {
        self.mem_slots.get(&slot).map(Vec::as_slice)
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

        let mut versions: Vec<(String, u32)> = Vec::new();

        let mut saw_legacy = false;
        let mut saw_modern = false;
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
            match yu_format::save::yssd::YssdSave::parse(&bytes, name.as_bytes()) {
                Ok(save) => {
                    versions.push((name.clone(), save.version));
                    match save.layout {
                        yu_format::save::yssd::YssdLayout::Legacy => saw_legacy = true,
                        yu_format::save::yssd::YssdLayout::Modern => saw_modern = true,
                    }

                    if self.block_codec.is_none() {
                        self.block_codec = save.entries.iter().find_map(yu_format::save::yssd::BlockCodec::detect);
                    }
                    let mut dnos = BTreeMap::new();
                    let mut saw_btype0 = false;
                    let mut nonzero_var = false;
                    for entry in &save.entries {
                        let var = if entry.btype == 0 { entry.var_id } else { 0 };
                        dnos.insert(entry.dno, var);
                        if entry.btype == 0 {
                            saw_btype0 = true;
                            nonzero_var |= entry.var_id != 0;
                        }

                        if entry.btype == 1 && self.learned_image_layout.is_none() {
                            if let Ok(raw) = entry.decompress(name.as_bytes()) {
                                if let Some(layout) = crate::image_block::detect_layout(&raw) {
                                    self.learned_image_layout = Some(layout);
                                    let detail = format!(
                                        "image block layout learned from {name}: A={} w/h@+{:#x}",
                                        layout.descriptor_len, layout.wh_offset
                                    );
                                    self.push_diag(error::info(code::CONTAINER, detail));
                                }
                            }
                        }
                    }
                    if saw_btype0 {
                        self.learned_btype0_var_id = Some(if nonzero_var {
                            crate::profile::Btype0VarId::Actual
                        } else {
                            crate::profile::Btype0VarId::Zero
                        });
                    }
                    self.slots.insert(
                        name.to_string(),
                        SlotFile {
                            name: name.to_string(),
                            size: bytes.len() as u64,
                            blocks: save.entries.len() as u32,
                            dnos,
                        },
                    );
                }
                Err(diag) => {
                    self.push_diag(error::recoverable(
                        code::CONTAINER,
                        format!("slot file parse failed: {name}: {diag}"),
                    ));
                }
            }
        }

        if !versions.is_empty() {
            self.learned_version = elect_version(&versions);
        }
        if saw_legacy {
            self.learned_layout = Some(yu_format::save::yssd::YssdLayout::Legacy);
        } else if saw_modern {
            self.learned_layout = Some(yu_format::save::yssd::YssdLayout::Modern);
        }
    }

    pub(crate) fn refresh_flushed_slot(&mut self, path: &Path, bytes: &[u8]) {
        if self.learned_version.is_none() || self.learned_layout.is_none() || path.parent() != Some(self.root.as_path())
        {
            self.refresh_slots();
            return;
        }
        let Some(name) = path.file_name().and_then(|name| name.to_str()) else {
            self.refresh_slots();
            return;
        };
        if name.bytes().any(|byte| byte.is_ascii_uppercase()) {
            self.refresh_slots();
            return;
        }
        if !name.ends_with(".sd") {
            return;
        }
        match yu_format::save::yssd::YssdSave::parse(bytes, name.as_bytes()) {
            Ok(save) => {
                if self.block_codec.is_none() {
                    self.block_codec = save.entries.iter().find_map(yu_format::save::yssd::BlockCodec::detect);
                }
                let mut dnos = BTreeMap::new();
                let mut saw_btype0 = false;
                let mut nonzero_var = false;
                for entry in &save.entries {
                    dnos.insert(entry.dno, if entry.btype == 0 { entry.var_id } else { 0 });
                    if entry.btype == 0 {
                        saw_btype0 = true;
                        nonzero_var |= entry.var_id != 0;
                    }
                    if entry.btype == 1 && self.learned_image_layout.is_none() {
                        if let Ok(raw) = entry.decompress(name.as_bytes()) {
                            if let Some(layout) = crate::image_block::detect_layout(&raw) {
                                self.learned_image_layout = Some(layout);
                                self.push_diag(error::info(
                                    code::CONTAINER,
                                    format!(
                                        "image block layout learned from {name}: A={} w/h@+{:#x}",
                                        layout.descriptor_len, layout.wh_offset
                                    ),
                                ));
                            }
                        }
                    }
                }
                if saw_btype0 && self.learned_btype0_var_id.is_none() {
                    self.learned_btype0_var_id = Some(if nonzero_var {
                        crate::profile::Btype0VarId::Actual
                    } else {
                        crate::profile::Btype0VarId::Zero
                    });
                }
                self.slots.insert(
                    name.to_string(),
                    SlotFile {
                        name: name.to_string(),
                        size: bytes.len() as u64,
                        blocks: save.entries.len() as u32,
                        dnos,
                    },
                );
            }
            Err(diag) => {
                self.slots.remove(name);
                self.push_diag(error::recoverable(
                    code::CONTAINER,
                    format!("slot file parse failed: {name}: {diag}"),
                ));
            }
        }
    }
}
