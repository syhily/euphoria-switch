use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};

use yu_log::Diag;
use yu_rt::event::{Domain, LoadedBlock, LoadedVar, VarSnapshot, VmEvent};
use yu_rt::tables::YscmTable;
use yu_rt::value::{ElemType, Value, VarRef, VarSpace};

use crate::error::{self, code};
use crate::fs::{NativeSaveFs, SaveFsHandle};

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SlotFile {
    pub name: String,

    pub size: u64,

    pub blocks: u32,

    pub dnos: BTreeMap<u32, u16>,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ReservedFact {
    pub dno: u32,

    pub btype: u8,

    pub var_id: u16,

    pub snap: Option<VarSnapshot>,

    pub subs: Vec<(u16, VarSnapshot)>,

    pub image: Option<yu_rt::event::CapturedImage>,
}

enum PreservedBlock {
    Modern(Vec<u8>),

    Legacy {
        btype: u8,
        strict: u8,
        var_id: u16,
        raw: Vec<u8>,
    },
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct SaveSnapshot {
    pub slots: Vec<SlotFile>,

    pub reservations: Vec<ReservedFact>,

    pub save_calls: u64,
    pub load_calls: u64,
    pub saveend_calls: u64,
    pub fileact_calls: u64,
}

pub struct SaveState {
    root: PathBuf,

    fs: SaveFsHandle,

    writable: bool,

    slots: BTreeMap<String, SlotFile>,

    container_version: Option<u32>,

    learned_version: Option<u32>,

    learned_layout: Option<yu_format::yssd::YssdLayout>,

    container_layout: Option<yu_format::yssd::YssdLayout>,

    learned_image_layout: Option<crate::image_block::Layout>,

    learned_btype0_var_id: Option<crate::profile::Btype0VarId>,

    block_codec: Option<yu_format::yssd::BlockCodec>,

    image_layout_override: Option<crate::image_block::Layout>,

    duplicate_dno_error: bool,

    reservations: BTreeMap<u32, ReservedFact>,

    staged_dnos: BTreeSet<u32>,

    staged_blocks: BTreeSet<u32>,

    mem_slots: BTreeMap<u32, Vec<u8>>,

    packed_mem: Option<Vec<u8>>,

    mem_pack_pending: bool,

    diags: std::collections::VecDeque<Diag>,
    diags_dropped: u64,
    save_calls: u64,
    load_calls: u64,
    saveend_calls: u64,
    fileact_calls: u64,
}

pub const MAX_DIAGS: usize = 8192;

pub const MAX_MEM_SLOT_BYTES: u32 = 64 * 1024 * 1024;

fn has_absolute_root(path: &Path) -> bool {
    path.is_absolute()
        || ["save:/", "sdmc:/", "romfs:/"].iter().any(|prefix| {
            path.as_os_str()
                .as_encoded_bytes()
                .starts_with(prefix.as_bytes())
        })
}

fn script_visible_root(root: &Path) -> PathBuf {
    use yu_format::Codec;
    let text = root.to_string_lossy().replace('\\', "/");
    let bytes = Codec::Cp932.encode_lossy(&text, b"save-root");
    Codec::Cp932
        .decode(&bytes, b"save-root")
        .map(PathBuf::from)
        .unwrap_or_else(|_| PathBuf::from(text))
}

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

    fn push_diag(&mut self, diag: Diag) {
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
            match yu_format::yssd::YssdSave::parse(&bytes, name.as_bytes()) {
                Ok(save) => {
                    versions.push((name.clone(), save.version));
                    match save.layout {
                        yu_format::yssd::YssdLayout::Legacy => saw_legacy = true,
                        yu_format::yssd::YssdLayout::Modern => saw_modern = true,
                    }

                    if self.block_codec.is_none() {
                        self.block_codec = save
                            .entries
                            .iter()
                            .find_map(yu_format::yssd::BlockCodec::detect);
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
            self.learned_layout = Some(yu_format::yssd::YssdLayout::Legacy);
        } else if saw_modern {
            self.learned_layout = Some(yu_format::yssd::YssdLayout::Modern);
        }
    }

    fn refresh_flushed_slot(&mut self, path: &Path, bytes: &[u8]) {
        if self.learned_version.is_none()
            || self.learned_layout.is_none()
            || path.parent() != Some(self.root.as_path())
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
        match yu_format::yssd::YssdSave::parse(bytes, name.as_bytes()) {
            Ok(save) => {
                if self.block_codec.is_none() {
                    self.block_codec = save
                        .entries
                        .iter()
                        .find_map(yu_format::yssd::BlockCodec::detect);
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

    pub fn apply_event(&mut self, ev: &VmEvent, yscm: &YscmTable) {
        let VmEvent::DomainCall {
            frame,
            domain: Domain::Save | Domain::File,
            name,
            ..
        } = ev
        else {
            return;
        };
        let args: Vec<(String, &Value)> = ev
            .domain_args(yscm)
            .map(|list| {
                list.into_iter()
                    .map(|a| (a.name.into_owned(), a.value))
                    .collect()
            })
            .unwrap_or_default();
        let command = name.as_str();
        match command {
            "SAVE" | "LOAD" | "SAVEEND" => {}
            "FILEACT" => {
                self.fileact_calls += 1;
                self.apply_fileact(*frame, &args);
            }
            "SAVEINFO" => {}
            "FILEINFO" => {}
            other => {
                self.push_diag(error::at_command(
                    error::unimplemented(
                        code::COMMAND_UNIMPLEMENTED,
                        format!("save/file domain command {other} is not wired"),
                    ),
                    *frame,
                    other,
                ));
            }
        }
    }

    pub fn reserve(&mut self, dno: u32, var: VarRef, snap: &VarSnapshot) -> Result<(), Diag> {
        self.save_calls += 1;
        self.check_reservable_dno(dno)?;
        self.reservations.insert(
            dno,
            ReservedFact {
                dno,
                btype: 0,
                var_id: var.id,
                snap: Some(snap.clone()),
                subs: Vec::new(),
                image: None,
            },
        );
        self.staged_dnos.insert(dno);
        self.staged_blocks.insert(dno);
        Ok(())
    }

    pub fn reserve_group(
        &mut self,
        dno: u32,
        _ty: ElemType,
        _group: u8,
        vars: &[(u16, VarSnapshot)],
    ) -> Result<(), Diag> {
        self.save_calls += 1;
        self.check_reservable_dno(dno)?;
        self.reservations.insert(
            dno,
            ReservedFact {
                dno,
                btype: 2,
                var_id: 0,
                snap: None,
                subs: vars.to_vec(),
                image: None,
            },
        );
        self.staged_dnos.insert(dno);
        self.staged_blocks.insert(dno);
        Ok(())
    }

    pub fn reserve_image(
        &mut self,
        dno: u32,
        image: &yu_rt::event::CapturedImage,
    ) -> Result<(), Diag> {
        self.save_calls += 1;
        self.check_reservable_dno(dno)?;
        let expected = image.len_bytes();
        if image.rgba.len() != expected || expected == 0 {
            return Err(error::recoverable(
                code::IMAGE_SHAPE,
                format!(
                    "invalid SAVE[ID] image shape: {}x{} needs {} bytes, has {}",
                    image.width,
                    image.height,
                    expected,
                    image.rgba.len()
                ),
            ));
        }
        self.reservations.insert(
            dno,
            ReservedFact {
                dno,
                btype: 1,
                var_id: 0,
                snap: None,
                subs: Vec::new(),
                image: Some(image.clone()),
            },
        );
        self.staged_dnos.insert(dno);
        self.staged_blocks.insert(dno);
        Ok(())
    }

    #[must_use]
    pub fn container_version(&self) -> Option<u32> {
        self.container_version.or(self.learned_version)
    }

    #[must_use]
    pub fn container_layout(&self) -> yu_format::yssd::YssdLayout {
        self.container_layout
            .or(self.learned_layout)
            .unwrap_or(yu_format::yssd::YssdLayout::Modern)
    }

    #[must_use]
    pub fn dno_limit(&self) -> u32 {
        match self.container_layout() {
            yu_format::yssd::YssdLayout::Modern => 1024,
            yu_format::yssd::YssdLayout::Legacy => u32::MAX,
        }
    }

    pub fn set_container_layout(&mut self, layout: yu_format::yssd::YssdLayout) {
        self.container_layout = Some(layout);
    }

    #[must_use]
    pub fn effective_image_layout(&self, version: u32) -> Option<crate::image_block::Layout> {
        self.image_layout_override
            .or(self.learned_image_layout)
            .or_else(|| crate::image_block::layout_for_container_version(version))
    }

    pub fn set_container_version(&mut self, version: u32) {
        self.container_version = Some(version);
    }

    #[must_use]
    pub fn block_codec(&self) -> Option<yu_format::yssd::BlockCodec> {
        self.block_codec
    }

    pub fn set_block_codec(&mut self, codec: yu_format::yssd::BlockCodec) {
        self.block_codec = Some(codec);
    }

    pub fn set_image_layout_override(&mut self, layout: Option<crate::image_block::Layout>) {
        self.image_layout_override = layout;
    }

    pub fn set_duplicate_dno_error(&mut self, reject: bool) {
        self.duplicate_dno_error = reject;
    }

    fn check_reservable_dno(&self, dno: u32) -> Result<(), Diag> {
        let limit = self.dno_limit();
        if dno > limit {
            return Err(error::recoverable(
                code::ARG_RANGE,
                format!("SAVE DNO={dno} out of range (0..={limit})"),
            ));
        }
        if self.duplicate_dno_error && self.staged_dnos.contains(&dno) {
            return Err(error::recoverable(
                code::ARG_RANGE,
                format!(
                    "SAVE DNO={dno} with MEM is reserved twice in the same flush window\
                     (official SAVE handler duplicate check simply returns -1, does not overwrite the previous block)"
                ),
            ));
        }
        Ok(())
    }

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
                format!(
                    "SAVE[FILE={file}] write failed: {e} (target {})",
                    path.display()
                ),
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
                    format!(
                        "SAVE[MEM=99999]: slot {slot} length {} exceeds u32",
                        raw.len()
                    ),
                )
            })?;

            let compressed = if raw.is_empty() {
                Vec::new()
            } else {
                yu_format::yssd::zlib_compress_level1(raw)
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

    pub fn load_mem_pack(&mut self, file: &str) -> Result<(), Diag> {
        self.load_calls += 1;
        let path = self.confined_path(file)?;
        let bytes = self.read_save_file(file, &path)?;
        let save = yu_format::yssd::YssdSave::parse(&bytes, file.as_bytes())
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
                    format!(
                        "LOAD[FILE={file} DNO=1024] slot {slot} header out of bounds (off={off})"
                    ),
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
                    format!(
                        "LOAD[FILE={file} DNO=1024] slot {slot} compressed length exceeds usize"
                    ),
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
            let raw = yu_format::yssd::zlib_decompress(comp, raw_len, file.as_bytes(), 1024)
                .map_err(|d| {
                    error::recoverable(
                        code::CONTAINER,
                        format!("LOAD[FILE={file} DNO=1024] slot {slot}: {d}"),
                    )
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

    fn existing_blocks(
        &self,
        path: &Path,
    ) -> Result<
        (
            Option<yu_format::yssd::YssdLayout>,
            BTreeMap<u32, PreservedBlock>,
        ),
        Diag,
    > {
        let bytes = match self.fs.read(path) {
            Ok(bytes) => bytes,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                return Ok((None, BTreeMap::new()))
            }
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
        let save = yu_format::yssd::YssdSave::parse(&bytes, b"existing").map_err(|d| {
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
                            &u32::try_from(entry.compressed.len())
                                .unwrap_or(u32::MAX)
                                .to_le_bytes(),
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

    fn is_player_save_name(file: &str) -> bool {
        let stem = file.strip_suffix(".sd").unwrap_or(file);
        stem.to_ascii_lowercase().starts_with("save")
    }

    fn build_container(
        &mut self,
        target_layout: Option<yu_format::yssd::YssdLayout>,
        target_version: Option<u32>,
        source: &str,
        diags: &mut Vec<Diag>,
        preserved: BTreeMap<u32, PreservedBlock>,
        mem_pack_block: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, Diag> {
        let codec = self.block_codec.unwrap_or_default();
        let version = match self
            .container_version
            .or(self.learned_version)
            .or(target_version)
        {
            Some(version) => version,
            None => {
                let version = codec.default_container_version();
                self.push_diag(error::verbose(
                    code::CONTAINER,
                    format!(
                        "{source}: no reference .sd and no official exe constant; container version falls back to \
                         the {} compression layer falls back to {version:#x}",
                        codec.as_str()
                    ),
                ));
                version
            }
        };
        let layout = self
            .container_layout
            .or(target_layout)
            .or(self.learned_layout)
            .unwrap_or(yu_format::yssd::YssdLayout::Modern);
        if layout == yu_format::yssd::YssdLayout::Legacy {
            return self.build_legacy_container(version, source, diags, preserved, mem_pack_block);
        }
        let mut writer = yu_format::yssd::YssdWriter::new(version);

        let save_profile = crate::profile::profile_for(version);

        let image_layout = self.effective_image_layout(version);
        let btype0_var_id = self
            .learned_btype0_var_id
            .or_else(|| save_profile.map(|p| p.btype0_var_id));

        for (dno, block) in preserved {
            match block {
                PreservedBlock::Modern(body) => writer.set_block(dno, body),
                PreservedBlock::Legacy { .. } => diags.push(error::verbose(
                    code::CONTAINER,
                    format!(
                        "{source} DNO={dno}: the existing file is a legacy record container but this write uses the modern block table; skipping the block"
                    ),
                )),
            }
        }
        for fact in self.reservations.values() {
            match fact.btype {
                0 => {
                    let Some(snap) = &fact.snap else { continue };
                    let payload = snapshot_payload(snap)?;

                    let var_id = match btype0_var_id {
                        Some(crate::profile::Btype0VarId::Zero) => 0,
                        _ => fact.var_id,
                    };
                    writer.set_block(
                        fact.dno,
                        yu_format::yssd::encode_block_body_with(
                            codec,
                            0,
                            1,
                            var_id,
                            &payload.to_bytes(),
                        ),
                    );
                }
                2 => {
                    let mut raws = Vec::with_capacity(fact.subs.len());
                    for (var_id, snap) in &fact.subs {
                        let payload = snapshot_payload(snap)?;
                        raws.push((*var_id, payload.to_bytes()));
                    }
                    let subs: Vec<yu_format::yssd::YssdSubBlockRaw<'_>> = raws
                        .iter()
                        .map(|(var_id, raw)| yu_format::yssd::YssdSubBlockRaw {
                            var_id: *var_id,
                            raw,
                        })
                        .collect();
                    writer.set_block(
                        fact.dno,
                        yu_format::yssd::encode_multi_body_with(codec, &subs),
                    );
                }
                1 => {
                    let Some(image) = &fact.image else { continue };
                    let Some(layout) = image_layout else {
                        diags.push(error::recoverable(
                            code::IMAGE_LAYOUT,
                            format!(
                                "{source} DNO={}: image block of container version {version:#x} \
                                 descriptor layout is not evidenced; skipping the thumbnail block (variable blocks still write)",
                                fact.dno
                            ),
                        ));
                        continue;
                    };
                    let raw = crate::image_block::encode(image, layout);

                    let body = if layout.is_v555() {
                        yu_format::yssd::encode_block_body_zlib9(1, 1, 0, &raw)
                    } else {
                        yu_format::yssd::encode_block_body_with(codec, 1, 1, 0, &raw)
                    };
                    writer.set_block(fact.dno, body);
                }
                other => {
                    return Err(error::recoverable(
                        code::INTERNAL,
                        format!("unknown reserved block type {other}"),
                    ));
                }
            }
        }
        if let Some(body) = mem_pack_block {
            writer.set_block(1024, body);
        }
        Ok(writer.build())
    }

    fn build_legacy_container(
        &mut self,
        version: u32,
        source: &str,
        diags: &mut Vec<Diag>,
        preserved: BTreeMap<u32, PreservedBlock>,
        mem_pack_block: Option<Vec<u8>>,
    ) -> Result<Vec<u8>, Diag> {
        let mut writer = yu_format::yssd::YssdLegacyWriter::new(version);
        for (dno, block) in preserved {
            match block {
                PreservedBlock::Legacy {
                    btype,
                    strict,
                    var_id,
                    raw,
                } => writer.set_block(dno, btype, strict, var_id, raw),
                PreservedBlock::Modern(_) => diags.push(error::verbose(
                    code::CONTAINER,
                    format!(
                        "{source} DNO={dno}: the existing file is a modern block table but this write uses legacy records; skipping the block"
                    ),
                )),
            }
        }
        for fact in self.reservations.values() {
            match fact.btype {
                0 => {
                    let Some(snap) = &fact.snap else { continue };
                    let payload = snapshot_payload(snap)?;
                    writer.set_block(fact.dno, 0, 0, 0, payload.to_bytes());
                }
                1 => {
                    let Some(image) = &fact.image else { continue };
                    let Some(layout) = self.effective_image_layout(version) else {
                        diags.push(error::recoverable(
                            code::IMAGE_LAYOUT,
                            format!(
                                "{source} DNO={}: legacy container (0.263) container version {version:#x} \
                                 image block layout is not evidenced; skipping the thumbnail block (variable blocks still write)",
                                fact.dno
                            ),
                        ));
                        continue;
                    };

                    writer.set_block(fact.dno, 1, 0, 0, crate::image_block::encode(image, layout));
                }
                2 => diags.push(error::recoverable(
                    code::CONTAINER,
                    format!(
                        "{source} DNO={}: the legacy (0.263) multi-variable block (btype 2) layout is not evidenced;\
                         skipping the block",
                        fact.dno
                    ),
                )),
                other => {
                    return Err(error::recoverable(
                        code::INTERNAL,
                        format!("unknown reserved block type {other}"),
                    ));
                }
            }
        }
        if mem_pack_block.is_some() {
            diags.push(error::verbose(
                code::CONTAINER,
                format!(
                    "{source}: the legacy container (0.263) has no SAVE[MEM=99999] memory pack; ignoring the block"
                ),
            ));
        }
        Ok(writer.build())
    }

    pub fn save_end(&mut self) {
        self.saveend_calls += 1;
        self.reservations.clear();
        self.staged_dnos.clear();
        self.staged_blocks.clear();

        self.mem_pack_pending = false;
        self.packed_mem = None;
    }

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

    fn read_save_file(&self, file: &str, path: &Path) -> Result<Vec<u8>, Diag> {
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

    fn decode_block(
        &self,
        bytes: &[u8],
        origin: &[u8],
        source: &str,
        dno: u32,
    ) -> Result<LoadedBlock, Diag> {
        let save = yu_format::yssd::YssdSave::parse(bytes, origin)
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
                let value = yu_format::yssd::YssdValue::parse(&raw, origin, dno)
                    .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                Ok(LoadedBlock {
                    vars: vec![LoadedVar {
                        var: None,
                        snap: payload_to_snapshot(&value, origin, dno)?,
                    }],
                })
            }
            2 => {
                let subs = yu_format::yssd::parse_multi_payload(&entry.compressed, origin, dno)
                    .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                let mut vars = Vec::with_capacity(subs.len());
                for sub in &subs {
                    let sraw = sub
                        .decompress(origin, dno)
                        .map_err(|d| error::recoverable(code::CONTAINER, format!("{d}")))?;
                    let value = yu_format::yssd::YssdValue::parse(&sraw, origin, dno)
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

    pub fn load_image(
        &mut self,
        file: &str,
        dno: u32,
    ) -> Result<yu_rt::event::CapturedImage, Diag> {
        self.load_calls += 1;
        let path = self.confined_path(file)?;
        let bytes = self.read_save_file(file, &path)?;
        self.decode_image(&bytes, file.as_bytes(), &format!("LOAD[FILE={file}"), dno)
    }

    pub fn load_image_mem(
        &mut self,
        slot: u32,
        dno: u32,
    ) -> Result<yu_rt::event::CapturedImage, Diag> {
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

    fn decode_image(
        &self,
        bytes: &[u8],
        origin: &[u8],
        source: &str,
        dno: u32,
    ) -> Result<yu_rt::event::CapturedImage, Diag> {
        let save = yu_format::yssd::YssdSave::parse(bytes, origin)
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
                format!(
                    "{source} DNO={dno}] is not an image block (btype={})",
                    entry.btype
                ),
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

    fn apply_fileact(&mut self, frame: u64, args: &[(String, &Value)]) {
        let mut file: Option<String> = None;
        let mut file2: Option<String> = None;
        let mut folder: Option<String> = None;
        let mut copy = false;
        let mut delete = false;
        let mut exec = false;
        let mut layer_export = false;
        for (name, value) in args {
            let flag = |v: &Value| v.as_int().map(|n| n != 0).unwrap_or(false);
            match name.as_str() {
                "FILE" => {
                    if let Value::Str(bytes) = value {
                        file = Some(decode_name(bytes));
                    }
                }
                "FILE2" => {
                    if let Value::Str(bytes) = value {
                        file2 = Some(decode_name(bytes));
                    }
                }
                "FOLDER" => {
                    if let Value::Str(bytes) = value {
                        folder = Some(decode_name(bytes));
                    }
                }
                "COPY" => copy = flag(value),
                "DELETE" => delete = flag(value),
                "EXEC" => {
                    exec = flag(value);
                }
                "ID" | "BMP" | "PNG" | "JPG" => layer_export = layer_export || flag(value),
                "PARAM" | "SET" => {}
                _ => {}
            }
        }
        if layer_export {
            self.push_diag(error::at_command(
                error::unimplemented(
                    code::COMMAND_UNIMPLEMENTED,
                    "FILEACT layer export (ID/BMP/PNG/JPG) is not implemented (needs a gfx layer pixel export surface)"
                        .to_string(),
                ),
                frame,
                "FILEACT",
            ));
        }
        if exec {
            self.push_diag(error::at_command(
                error::info(
                    code::EXEC_REFUSED,
                    "FILEACT[EXEC] host security policy rejects external programs (official launches a subprocess; this kernel does not run EXEs)".to_string(),
                ),
                frame,
                "FILEACT",
            ));
        }
        if copy {
            self.fileact_copy(frame, file.as_deref(), file2.as_deref());
        }
        if delete {
            if let Some(folder) = folder.filter(|_| file.is_none()) {
                self.fileact_delete_dir(frame, &folder);
            } else {
                self.fileact_delete_file(frame, file.as_deref());
            }
        }
    }

    fn fileact_copy(&mut self, frame: u64, file: Option<&str>, file2: Option<&str>) {
        let (Some(from), Some(to)) = (file, file2) else {
            self.push_diag(error::at_command(
                error::recoverable(code::ARG_MISSING, "FILEACT[COPY] needs FILE and FILE2"),
                frame,
                "FILEACT",
            ));
            return;
        };
        if !self.writable {
            self.push_diag(error::at_command(
                error::recoverable(
                    code::WRITE_REFUSED,
                    format!("FILEACT[COPY {from} -> {to}] rejected: the save root is in read-only observation mode"),
                ),
                frame,
                "FILEACT",
            ));
            return;
        }
        let (src, dst) = match (self.confined_path(from), self.confined_path(to)) {
            (Ok(s), Ok(d)) => (s, d),
            (Err(d), _) | (_, Err(d)) => {
                self.push_diag(error::at_command(d, frame, "FILEACT"));
                return;
            }
        };
        match self.fs.copy(&src, &dst) {
            Ok(n) => {
                self.refresh_slots();
                self.push_diag(error::at_command(
                    error::info(
                        code::COMMAND_UNIMPLEMENTED,
                        format!("FILEACT[COPY] {from} -> {to}({n}B)"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_MISSING,
                        format!("FILEACT[COPY] source does not exist: {from}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_WRITE,
                        format!("FILEACT[COPY] failed: {from} -> {to}: {e}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
        }
    }

    fn fileact_delete_file(&mut self, frame: u64, file: Option<&str>) {
        let Some(file) = file else {
            self.push_diag(error::at_command(
                error::recoverable(code::ARG_MISSING, "FILEACT[DELETE] missing FILE"),
                frame,
                "FILEACT",
            ));
            return;
        };
        if !self.writable {
            self.push_diag(error::at_command(
                error::recoverable(
                    code::WRITE_REFUSED,
                    format!("FILEACT[DELETE {file}] rejected: the save root is in read-only observation mode"),
                ),
                frame,
                "FILEACT",
            ));
            return;
        }
        let path = match self.confined_path(file) {
            Ok(path) => path,
            Err(diag) => {
                self.push_diag(error::at_command(diag, frame, "FILEACT"));
                return;
            }
        };
        match self.fs.remove_file(&path) {
            Ok(()) => {
                self.refresh_slots();
                self.push_diag(error::at_command(
                    error::info(
                        code::FILE_DELETED,
                        format!("FILEACT[DELETE] deleted {file}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.push_diag(error::at_command(
                    error::verbose(
                        code::FILE_MISSING,
                        format!("FILEACT[DELETE] target does not exist (idempotent): {file}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_WRITE,
                        format!("FILEACT[DELETE] failed: {file}: {e}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
        }
    }

    fn fileact_delete_dir(&mut self, frame: u64, folder: &str) {
        if !self.writable {
            self.push_diag(error::at_command(
                error::recoverable(
                    code::WRITE_REFUSED,
                    format!("FILEACT[DELETE FOLDER {folder}] rejected: the save root is in read-only observation mode"),
                ),
                frame,
                "FILEACT",
            ));
            return;
        }
        let path = match self.confined_path(folder) {
            Ok(path) => path,
            Err(diag) => {
                self.push_diag(error::at_command(diag, frame, "FILEACT"));
                return;
            }
        };

        match self.fs.remove_dir(&path) {
            Ok(()) => {
                self.push_diag(error::at_command(
                    error::info(
                        code::FILE_DELETED,
                        format!("FILEACT[DELETE] removed the empty folder {folder}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_MISSING,
                        format!("FILEACT[DELETE] folder does not exist: {folder}"),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
            Err(e) => {
                self.push_diag(error::at_command(
                    error::recoverable(
                        code::FILE_WRITE,
                        format!(
                            "FILEACT[DELETE] folder failed (empty folders only): {folder}: {e}"
                        ),
                    ),
                    frame,
                    "FILEACT",
                ));
            }
        }
    }

    fn confined_path(&self, name: &str) -> Result<PathBuf, Diag> {
        if name.is_empty() {
            return Err(error::recoverable(code::ARG_MISSING, "path name is empty"));
        }
        let raw = Path::new(name);

        if has_absolute_root(raw) {
            for comp in raw.components() {
                if matches!(comp, std::path::Component::ParentDir) {
                    return Err(error::recoverable(
                        code::PATH_ESCAPE,
                        format!("path contains `..`: {name}"),
                    ));
                }
            }

            let visible_root = script_visible_root(&self.root);
            let (target, lexical_ok) =
                if raw == visible_root.as_path() || raw.starts_with(&visible_root) {
                    let rel = raw.strip_prefix(&visible_root).unwrap_or(Path::new(""));
                    let target = self.root.join(rel);
                    let ok = target == self.root || target.starts_with(&self.root);
                    (target, ok)
                } else {
                    let ok = raw == self.root.as_path() || raw.starts_with(&self.root);
                    (raw.to_path_buf(), ok)
                };

            let (Some(root), Some(resolved)) = (
                self.fs.canonicalize(&self.root),
                self.fs.canonicalize(&target),
            ) else {
                return if lexical_ok {
                    Ok(target)
                } else {
                    Err(error::recoverable(
                        code::PATH_ESCAPE,
                        format!("absolute path outside the save root: {name}"),
                    ))
                };
            };
            return if resolved.starts_with(&root) {
                Ok(resolved)
            } else {
                Err(error::recoverable(
                    code::PATH_ESCAPE,
                    format!("target escapes the save root after resolution: {name}"),
                ))
            };
        }

        let mut normalized = name.replace('\\', "/");

        while normalized.contains("//") {
            normalized = normalized.replace("//", "/");
        }
        let normalized = normalized.strip_prefix("./").unwrap_or(&normalized);
        let rel = normalized.strip_prefix("save/").unwrap_or(normalized);
        if rel.is_empty() {
            return Err(error::recoverable(code::ARG_MISSING, "path name is empty"));
        }
        if rel.split('/').any(|c| c == "..") {
            return Err(error::recoverable(
                code::PATH_ESCAPE,
                format!("path contains `..`: {name}"),
            ));
        }

        if rel.starts_with('/') || (cfg!(windows) && rel.contains(':')) {
            return Err(error::recoverable(
                code::PATH_ESCAPE,
                format!("path is absolute or drive-prefixed; rejected: {name}"),
            ));
        }
        let joined = self.root.join(rel);
        let Some(resolved) = self.fs.canonicalize(&joined) else {
            return Ok(joined);
        };
        let Some(root) = self.fs.canonicalize(&self.root) else {
            return Err(error::recoverable(
                code::PATH_ESCAPE,
                "save root does not exist (cannot check boundaries)",
            ));
        };
        if resolved.starts_with(&root) {
            Ok(resolved)
        } else {
            Err(error::recoverable(
                code::PATH_ESCAPE,
                format!("target escapes the save root after resolution: {name}"),
            ))
        }
    }
}

fn snapshot_payload(snap: &VarSnapshot) -> Result<yu_format::yssd::YssdValue, Diag> {
    let ty = match snap.ty {
        ElemType::Int => yu_format::yssd::YssdValueType::Int,
        ElemType::Float => yu_format::yssd::YssdValueType::Flt,
        ElemType::Str => yu_format::yssd::YssdValueType::Str,
    };
    let mut data = Vec::new();
    for value in &snap.data {
        match (snap.ty, value) {
            (ElemType::Int, Value::Int(n)) => data.extend_from_slice(&n.to_le_bytes()),
            (ElemType::Int, _) => data.extend_from_slice(&0i64.to_le_bytes()),
            (ElemType::Float, Value::Float(f)) => data.extend_from_slice(&f.to_le_bytes()),
            (ElemType::Float, _) => data.extend_from_slice(&0f64.to_le_bytes()),
            (ElemType::Str, Value::Str(bytes)) => {
                data.extend_from_slice(&(bytes.len() as u32).to_le_bytes());
                data.extend_from_slice(bytes);
            }
            (ElemType::Str, _) => data.extend_from_slice(&0u32.to_le_bytes()),
        }
    }
    Ok(yu_format::yssd::YssdValue {
        ty,
        dims: snap.dims.clone(),
        data,
    })
}

fn elect_version(samples: &[(String, u32)]) -> Option<u32> {
    if samples.is_empty() {
        return None;
    }
    let is_slot_save = |name: &str| {
        let bytes = name.as_bytes();
        bytes.len() == 12
            && bytes.starts_with(b"save")
            && bytes[4..9].iter().all(u8::is_ascii_digit)
            && bytes.ends_with(b".sd")
    };
    let mut system: Option<u32> = None;
    let mut system_agree = true;
    for (name, version) in samples {
        if is_slot_save(name) {
            continue;
        }
        match system {
            None => system = Some(*version),
            Some(v) if v == *version => {}
            Some(_) => {
                system_agree = false;
                break;
            }
        }
    }
    if system_agree {
        if let Some(version) = system {
            return Some(version);
        }
    }
    let mut counts: BTreeMap<u32, usize> = BTreeMap::new();
    for (_, version) in samples {
        *counts.entry(*version).or_default() += 1;
    }
    counts
        .into_iter()
        .max_by_key(|&(version, count)| (count, std::cmp::Reverse(version)))
        .map(|(version, _)| version)
}

fn container_version_of(head: &[u8]) -> Option<u32> {
    if head.len() < 8 || &head[..4] != b"YSSD" {
        return None;
    }
    Some(u32::from_le_bytes([head[4], head[5], head[6], head[7]]))
}

fn payload_to_snapshot(
    value: &yu_format::yssd::YssdValue,
    origin: &[u8],
    dno: u32,
) -> Result<VarSnapshot, Diag> {
    let ty = match value.ty {
        yu_format::yssd::YssdValueType::Int => ElemType::Int,
        yu_format::yssd::YssdValueType::Flt => ElemType::Float,
        yu_format::yssd::YssdValueType::Str => ElemType::Str,
    };
    let count = value.element_count() as usize;
    let mut data = Vec::with_capacity(count);
    match ty {
        ElemType::Int | ElemType::Float => {
            for chunk in value.data.chunks_exact(8) {
                if ty == ElemType::Int {
                    data.push(Value::Int(i64::from_le_bytes(
                        chunk.try_into().expect("8B"),
                    )));
                } else {
                    data.push(Value::Float(f64::from_le_bytes(
                        chunk.try_into().expect("8B"),
                    )));
                }
            }
        }
        ElemType::Str => {
            let mut cursor = 0usize;
            for _ in 0..count {
                let Some(head) = value.data.get(cursor..cursor + 4) else {
                    break;
                };
                let len = u32::from_le_bytes(head.try_into().expect("4B")) as usize;
                cursor += 4;
                let Some(bytes) = value.data.get(cursor..cursor + len) else {
                    break;
                };
                data.push(Value::Str(bytes.to_vec()));
                cursor += len;
            }
        }
    }
    if data.len() != count {
        return Err(error::recoverable(
            code::CONTAINER,
            format!(
                "DNO={dno} ({}): element count mismatch, decoded {}",
                String::from_utf8_lossy(origin),
                count
            ),
        ));
    }
    Ok(VarSnapshot {
        ty,
        dims: value.dims.clone(),
        data,
    })
}

fn space_for(ty: yu_format::yssd::YssdValueType) -> VarSpace {
    match ty {
        yu_format::yssd::YssdValueType::Int | yu_format::yssd::YssdValueType::Flt => VarSpace::At,
        yu_format::yssd::YssdValueType::Str => VarSpace::Dollar,
    }
}

fn decode_name(bytes: &[u8]) -> String {
    match yu_format::Codec::Cp932.decode(bytes, b"save-name") {
        Ok(text) => text,
        Err(_) => String::from_utf8_lossy(bytes).into_owned(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fileact_exec_is_host_policy_info() {
        let mut state = SaveState::new("target/tmp/sv-exec-info", false);
        let flag = Value::Int(1);
        state.apply_fileact(7, &[("EXEC".to_string(), &flag)]);
        let diags = state.take_diags();
        assert_eq!(diags.len(), 1);
        assert_eq!(diags[0].code.as_ref(), code::EXEC_REFUSED);
        assert_eq!(diags[0].severity.as_str(), "Info");
        assert!(
            diags[0].detail.contains("host security policy"),
            "{}",
            diags[0].detail
        );
    }

    fn int_snapshot(vals: &[i64], dims: &[u32]) -> VarSnapshot {
        VarSnapshot {
            ty: ElemType::Int,
            dims: dims.to_vec(),
            data: vals.iter().map(|&v| Value::Int(v)).collect(),
        }
    }

    #[test]
    fn reserve_snapshots_value_and_saveend_clears() {
        let mut state = SaveState::new("target/tmp/sv-unit-1", false);
        state
            .reserve(
                12,
                VarRef::new(VarSpace::At, 0x0a43),
                &int_snapshot(&[7, 9], &[2]),
            )
            .expect("reserve");
        assert_eq!(state.reservations_len(), 1);
        let snap = state.snapshot();
        assert_eq!(snap.reservations[0].dno, 12);
        assert_eq!(snap.reservations[0].btype, 0);
        assert_eq!(snap.reservations[0].var_id, 0x0a43);
        assert_eq!(
            snap.reservations[0].snap.as_ref().expect("snap").data,
            vec![Value::Int(7), Value::Int(9)]
        );
        assert_eq!(snap.save_calls, 1);

        state
            .reserve(12, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
            .expect("reserve again");
        assert_eq!(state.reservations_len(), 1);
        assert_eq!(state.snapshot().reservations[0].var_id, 1);
        state.save_end();
        assert_eq!(state.reservations_len(), 0);
        assert_eq!(state.snapshot().saveend_calls, 1);
    }

    #[test]
    fn flush_is_refused_on_readonly_root() {
        let root = temp_root("sv-unit-2-must-not-exist");
        let mut state = SaveState::new(&root, true);
        state
            .reserve(1, VarRef::new(VarSpace::At, 5), &int_snapshot(&[5], &[]))
            .expect("reserve");

        state.writable = false;
        let err = state.flush("n1.sd").expect_err("refused");
        assert_eq!(err.code, code::WRITE_REFUSED);
        assert!(!root.join("n1.sd").exists());
    }

    #[test]
    fn flush_writes_official_container_and_load_roundtrips() {
        let root = temp_root("sv-unit-6");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut state = SaveState::new(&root, true);

        state.set_container_version(0x1e0);

        state
            .reserve(
                1,
                VarRef::new(VarSpace::At, 2264),
                &int_snapshot(&[0, 6, 0], &[3]),
            )
            .expect("reserve int");
        let str_snap = VarSnapshot {
            ty: ElemType::Str,
            dims: Vec::new(),
            data: vec![Value::Str("テスト".as_bytes().to_vec())],
        };
        state
            .reserve(2, VarRef::new(VarSpace::Dollar, 1112), &str_snap)
            .expect("reserve str");
        state
            .reserve_group(3, ElemType::Int, 2, &[(1161, int_snapshot(&[1, 2], &[2]))])
            .expect("reserve group");
        state.flush("gsd-test.sd").expect("flush");
        assert!(root.join("gsd-test.sd").exists());

        assert_eq!(
            state.reservations_len(),
            0,
            "block snapshots must be released after flush"
        );

        let block = state.load_block("gsd-test.sd", 1).expect("load 1");
        assert_eq!(block.vars.len(), 1);
        assert!(block.vars[0].var.is_none());
        assert_eq!(
            block.vars[0].snap.data,
            vec![Value::Int(0), Value::Int(6), Value::Int(0)]
        );
        let block = state.load_block("gsd-test.sd", 3).expect("load 3");
        assert_eq!(block.vars.len(), 1);
        assert_eq!(block.vars[0].var, Some(VarRef::new(VarSpace::At, 1161)));
        assert_eq!(block.vars[0].snap.data, vec![Value::Int(1), Value::Int(2)]);

        let bytes = std::fs::read(root.join("gsd-test.sd")).unwrap();
        let save = yu_format::yssd::YssdSave::parse(&bytes, b"gsd-test.sd").expect("parse");
        assert_eq!(save.entries.len(), 3);
        assert_eq!(save.entry(1).expect("dno1").var_id, 2264);
        assert_eq!(save.entry(2).expect("dno2").var_id, 1112);
        assert_eq!(save.entry(3).expect("dno3").btype, 2);
        assert_eq!(save.entry(2).expect("dno2").var_id, 1112);
        state.save_end();
        assert_eq!(state.reservations_len(), 0);
    }

    #[test]
    fn flush_releases_blocks_before_next_file() {
        let root = temp_root("sv-flush-scope");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).expect("root");
        let mut state = SaveState::new(&root, true);
        state.set_container_version(0x1e0);
        state
            .reserve(
                5,
                VarRef::new(VarSpace::At, 1180),
                &int_snapshot(&[9, 9, 9, 9], &[2, 2]),
            )
            .expect("reserve main block");
        state.flush("main-test.sd").expect("flush main");
        assert_eq!(
            state.reservations_len(),
            0,
            "block snapshots must be released after flush"
        );

        state
            .reserve(
                1,
                VarRef::new(VarSpace::At, 6686),
                &int_snapshot(&[1, 1, 1, 1], &[4]),
            )
            .expect("reserve kidoku block");
        state.flush("kidoku-test.sd").expect("flush kidoku");

        let bytes = std::fs::read(root.join("kidoku-test.sd")).expect("read kidoku");
        let save = yu_format::yssd::YssdSave::parse(&bytes, b"kidoku-test.sd").expect("parse");
        assert_eq!(
            save.entries.len(),
            1,
            "kidoku must not take blocks from the main save"
        );
        assert_eq!(save.entry(1).expect("dno1").var_id, 6686);

        let bytes = std::fs::read(root.join("main-test.sd")).expect("read main");
        let save = yu_format::yssd::YssdSave::parse(&bytes, b"main-test.sd").expect("parse");
        assert_eq!(save.entries.len(), 1);
        assert_eq!(save.entry(5).expect("dno5").var_id, 1180);
    }

    #[test]
    fn load_missing_file_is_reported() {
        let mut state = SaveState::new("target/tmp/sv-unit-7", false);
        let err = state.load_block("none.sd", 1).expect_err("missing");
        assert_eq!(err.code, code::FILE_MISSING);
    }

    #[test]
    fn legacy_layout_learned_from_disk_allows_high_dno_and_rewrites_exactly() {
        let root = temp_root("sv-unit-legacy");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let initial = {
            let mut data = Vec::new();
            data.extend_from_slice(&3i64.to_le_bytes());
            data.extend_from_slice(&4i64.to_le_bytes());
            let value = yu_format::yssd::YssdValue {
                ty: yu_format::yssd::YssdValueType::Int,
                dims: vec![2],
                data,
            };
            let mut writer = yu_format::yssd::YssdLegacyWriter::new(0x107);
            writer.set_block(1, 0, 0, 0, value.to_bytes());
            writer.build()
        };
        std::fs::write(root.join("gsd.sd"), &initial).unwrap();

        let mut state = SaveState::new(&root, true);
        state.refresh_slots();
        assert_eq!(
            state.container_layout(),
            yu_format::yssd::YssdLayout::Legacy
        );
        assert_eq!(state.dno_limit(), u32::MAX);

        state.flush("gsd.sd").expect("rewrite gsd");
        assert_eq!(std::fs::read(root.join("gsd.sd")).unwrap(), initial);

        state
            .reserve(
                2010,
                VarRef::new(VarSpace::Dollar, 1112),
                &int_snapshot(&[7, 8], &[2]),
            )
            .expect("reserve dno 2010");
        let image = yu_rt::event::CapturedImage {
            width: 4,
            height: 3,
            rgba: (0..48).map(|i| (i * 5) as u8).collect(),
        };
        state.reserve_image(2, &image).expect("reserve thumb");
        state.flush("save002.sd").expect("flush legacy save");
        let bytes = std::fs::read(root.join("save002.sd")).unwrap();
        assert_eq!(&bytes[0x0c..0x10], &[0, 0, 0, 0], "legacy header +0x0C = 0");
        let save = yu_format::yssd::YssdSave::parse(&bytes, b"save002.sd").unwrap();
        assert_eq!(save.layout, yu_format::yssd::YssdLayout::Legacy);
        assert!(save.entry(2010).is_some(), "high DNO not written");
        assert_eq!(
            save.entry(2).expect("thumb").btype,
            1,
            "thumbnail block type"
        );
        let block = state.load_block("save002.sd", 2010).expect("load 2010");
        assert_eq!(block.vars[0].snap.dims, vec![2]);
        assert_eq!(block.vars[0].snap.data, vec![Value::Int(7), Value::Int(8)]);
        assert_eq!(
            state.load_image("save002.sd", 2).expect("load thumb"),
            image
        );
    }

    #[test]
    fn official_style_save_teaches_image_layout_and_var_id() {
        let root = temp_root("sv-unit-learn-layout");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let image = yu_rt::event::CapturedImage {
            width: 2,
            height: 2,
            rgba: vec![0x40; 16],
        };
        let value = yu_format::yssd::YssdValue {
            ty: yu_format::yssd::YssdValueType::Int,
            dims: Vec::new(),
            data: 5i64.to_le_bytes().to_vec(),
        };
        let mut writer = yu_format::yssd::YssdWriter::new(0x00c0);
        writer.set_block(
            1,
            yu_format::yssd::encode_block_body(0, 1, 0, &value.to_bytes()),
        );
        writer.set_block(
            3,
            yu_format::yssd::encode_block_body(
                1,
                1,
                0,
                &crate::image_block::encode(&image, crate::image_block::LAYOUT_0292),
            ),
        );
        std::fs::write(root.join("save00001.sd"), writer.build()).unwrap();

        let mut state = SaveState::new(&root, true);
        state.refresh_slots();
        assert_eq!(
            state.effective_image_layout(0x00C0),
            Some(crate::image_block::LAYOUT_0292),
            "the mirror layout must be learned from official saves, not from the static 0xC0 table (0x5F0)"
        );
        assert_eq!(
            state.learned_btype0_var_id,
            Some(crate::profile::Btype0VarId::Zero),
            "official 0.289 btype0 var_id is all zeros"
        );

        state
            .reserve(
                1,
                VarRef::new(VarSpace::Dollar, 1112),
                &int_snapshot(&[1], &[]),
            )
            .unwrap();
        state.reserve_image(3, &image).unwrap();
        state.flush("save00002.sd").unwrap();
        let bytes = std::fs::read(root.join("save00002.sd")).unwrap();
        let save = yu_format::yssd::YssdSave::parse(&bytes, b"save00002.sd").unwrap();
        assert_eq!(save.entry(1).expect("dno1").var_id, 0, "var_id policy");
        let raw = save.entry(3).expect("dno3").decompress(b"x").unwrap();
        assert_eq!(
            u32::from_le_bytes(raw[0..4].try_into().unwrap()),
            0x2b0,
            "the image A segment must match the official sample"
        );
    }

    #[test]
    fn refresh_slots_reads_container_facts() {
        let payload = yu_format::yssd::YssdValue {
            ty: yu_format::yssd::YssdValueType::Int,
            dims: Vec::new(),
            data: 5i64.to_le_bytes().to_vec(),
        };
        let mut writer = yu_format::yssd::YssdWriter::new(0x1e0);
        writer.set_block(
            1,
            yu_format::yssd::encode_block_body(0, 1, 0x0a43, &payload.to_bytes()),
        );
        let bytes = writer.build();
        let root = temp_root("sv-unit-4");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("t.sd"), &bytes).unwrap();

        let mut state = SaveState::new(&root, false);
        state.refresh_slots();
        let slots: Vec<_> = state.slots().collect();
        assert_eq!(slots.len(), 1);
        assert_eq!(slots[0].name, "t.sd");
        assert_eq!(slots[0].blocks, 1);
        assert_eq!(slots[0].dnos.get(&1), Some(&0x0a43));
    }

    fn write_minimal_sd(path: &Path, version: u32) {
        let payload = yu_format::yssd::YssdValue {
            ty: yu_format::yssd::YssdValueType::Int,
            dims: Vec::new(),
            data: 400i64.to_le_bytes().to_vec(),
        };
        let mut writer = yu_format::yssd::YssdWriter::new(version);
        writer.set_block(
            1,
            yu_format::yssd::encode_block_body(0, 1, 0x0a43, &payload.to_bytes()),
        );
        std::fs::write(path, writer.build()).unwrap();
    }

    fn sd_version(path: &Path) -> u32 {
        let bytes = std::fs::read(path).unwrap();
        yu_format::yssd::YssdSave::parse(&bytes, b"t.sd")
            .unwrap()
            .version
    }

    #[test]
    fn new_slot_uses_learned_official_version() {
        let root = temp_root("sv-learned-version");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        write_minimal_sd(&root.join("gsd.sd"), 0x138);

        let mut state = SaveState::new(&root, true);
        state.refresh_slots();
        assert_eq!(state.container_version(), Some(0x138));
        state
            .reserve(1, VarRef::new(VarSpace::At, 1), &int_snapshot(&[400], &[]))
            .expect("reserve");
        state.flush("save00002.sd").expect("flush");
        assert_eq!(sd_version(&root.join("save00002.sd")), 0x138);
    }

    #[test]
    fn system_slot_version_beats_poisoned_player_slot() {
        let root = temp_root("sv-learned-system");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        write_minimal_sd(&root.join("gsd.sd"), 0x138);
        write_minimal_sd(&root.join("save00002.sd"), 0x1da);

        let mut state = SaveState::new(&root, true);
        state.refresh_slots();
        assert_eq!(state.container_version(), Some(0x138));
        state
            .reserve(1, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
            .expect("reserve");
        state.flush("save00003.sd").expect("flush");
        assert_eq!(sd_version(&root.join("save00003.sd")), 0x138);
    }

    #[test]
    fn empty_dir_falls_back_to_codec_default_version() {
        for (tag, codec, want) in [
            ("sv-default-zlib", yu_format::yssd::BlockCodec::Zlib, 0x1e0),
            (
                "sv-default-snappy",
                yu_format::yssd::BlockCodec::Snappy,
                0x1e1,
            ),
        ] {
            let root = temp_root(tag);
            let _ = std::fs::remove_dir_all(&root);
            std::fs::create_dir_all(&root).unwrap();
            let mut state = SaveState::new(&root, true);
            state.set_block_codec(codec);
            state
                .reserve(1, VarRef::new(VarSpace::At, 1), &int_snapshot(&[7], &[]))
                .expect("reserve");
            state.flush("save00001.sd").expect("flush");
            assert_eq!(sd_version(&root.join("save00001.sd")), want);
            assert!(
                state
                    .take_diags()
                    .iter()
                    .any(|d| d.detail.contains("falls back")),
                "the fallback version must leave a diagnostic"
            );
        }
    }

    #[test]
    fn injected_official_version_wins_over_learned() {
        let root = temp_root("sv-injected-version");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        write_minimal_sd(&root.join("gsd.sd"), 0x1da);

        let mut state = SaveState::new(&root, true);
        state.set_container_version(0x138);
        state.refresh_slots();
        state
            .reserve(1, VarRef::new(VarSpace::At, 1), &int_snapshot(&[1], &[]))
            .expect("reserve");
        state.flush("save00002.sd").expect("flush");
        assert_eq!(sd_version(&root.join("save00002.sd")), 0x138);
    }

    #[test]
    fn fs_device_save_root_is_absolute() {
        let state = SaveState::new("save:/", false);
        assert_eq!(
            state.confined_path("save:/save00001.sd").unwrap(),
            PathBuf::from("save:/save00001.sd")
        );
    }

    #[test]
    fn confined_path_rejects_escape() {
        let state = SaveState::new("target/tmp/sv-unit-5", false);
        assert_eq!(
            state.confined_path("../outside.sd").unwrap_err().code,
            code::PATH_ESCAPE
        );
        #[cfg(windows)]
        assert_eq!(
            state.confined_path("C:\\abs.sd").unwrap_err().code,
            code::PATH_ESCAPE
        );
        assert_eq!(state.confined_path("").unwrap_err().code, code::ARG_MISSING);
    }

    #[test]
    fn confined_path_maps_relative_save_prefix_into_root() {
        let root = temp_root("sv-unit-rel");
        std::fs::create_dir_all(&root).unwrap();
        let state = SaveState::new(&root, false);
        assert_eq!(
            state.confined_path("save/save001.sd").unwrap(),
            root.join("save001.sd")
        );
        assert_eq!(
            state.confined_path("save\\save001.sd").unwrap(),
            root.join("save001.sd")
        );

        assert_eq!(
            state.confined_path("save//save001.sd").unwrap(),
            root.join("save001.sd")
        );

        assert_eq!(state.confined_path("gsd.sd").unwrap(), root.join("gsd.sd"));

        assert_eq!(
            state.confined_path("save/../x.sd").unwrap_err().code,
            code::PATH_ESCAPE
        );

        #[cfg(windows)]
        assert_eq!(
            state.confined_path("C:/Windows/x.sd").unwrap_err().code,
            code::PATH_ESCAPE
        );
        for escape in ["/etc/passwd", "//server/share/x.sd"] {
            assert_eq!(
                state.confined_path(escape).unwrap_err().code,
                code::PATH_ESCAPE,
                "the absolute form must be rejected: {escape}"
            );
        }
    }

    #[test]
    fn image_block_roundtrips_through_container() {
        let root = temp_root("sv-unit-image");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut state = SaveState::new(&root, true);
        state.set_container_version(0x1e0);
        let image = yu_rt::event::CapturedImage {
            width: 4,
            height: 3,
            rgba: (0..48).map(|i| (i * 5) as u8).collect(),
        };
        state.reserve_image(3, &image).expect("reserve");
        state.flush("thumb.sd").expect("flush");

        let bytes = std::fs::read(root.join("thumb.sd")).unwrap();
        let save = yu_format::yssd::YssdSave::parse(&bytes, b"thumb.sd").unwrap();
        let entry = save.entry(3).expect("DNO3");
        assert_eq!(entry.btype, 1);
        let raw = entry.decompress(b"thumb.sd").unwrap();
        assert_eq!(&raw[0..4], &1600u32.to_le_bytes());
        assert_eq!(&raw[4..8], &(4u32 * 3 * 4).to_le_bytes());
        assert_eq!(raw.len(), 8 + 1600 + 48);

        let back = state.load_image("thumb.sd", 3).expect("load_image");
        assert_eq!(back, image);
        let _ = std::fs::remove_dir_all(&root);
    }

    fn temp_root(name: &str) -> PathBuf {
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("../../target/tmp")
            .join(name)
    }

    #[test]
    fn image_block_uses_0479_layout_when_container_is_0138() {
        let root = temp_root("sv-unit-image-0479");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut state = SaveState::new(&root, true);
        state.set_container_version(0x0138);
        let image = yu_rt::event::CapturedImage {
            width: 137,
            height: 102,
            rgba: vec![0x11; 137 * 102 * 4],
        };
        state.reserve_image(3, &image).expect("reserve");
        state
            .reserve(
                1,
                VarRef::new(VarSpace::At, 2264),
                &int_snapshot(&[7], &[1]),
            )
            .expect("reserve int");
        state.flush("thumb0479.sd").expect("flush");
        let bytes = std::fs::read(root.join("thumb0479.sd")).unwrap();
        let save = yu_format::yssd::YssdSave::parse(&bytes, b"thumb0479.sd").unwrap();
        let entry = save.entry(3).expect("DNO3");
        assert_eq!(entry.btype, 1);
        let raw = entry.decompress(b"thumb0479.sd").unwrap();
        assert_eq!(&raw[0..4], &1536u32.to_le_bytes());
        assert_eq!(&raw[4..8], &(137u32 * 102 * 4).to_le_bytes());
        let a = &raw[8..8 + 1536];
        assert_eq!(u32::from_le_bytes(a[0x70..0x74].try_into().unwrap()), 137);
        assert_eq!(u32::from_le_bytes(a[0x74..0x78].try_into().unwrap()), 102);
        assert_eq!(
            save.entry(1).expect("DNO1").var_id,
            0,
            "official 0.479 writes var_id 0 for block type 0"
        );
        let back = state.load_image("thumb0479.sd", 3).expect("load_image");
        assert_eq!(back, image);
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn image_block_is_skipped_for_unknown_container_version() {
        let root = temp_root("sv-unit-image-unknown");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let mut state = SaveState::new(&root, true);
        state.set_container_version(0x0555);
        let image = yu_rt::event::CapturedImage {
            width: 2,
            height: 2,
            rgba: vec![0x22; 16],
        };
        state.reserve_image(3, &image).expect("reserve");
        state
            .reserve(
                1,
                VarRef::new(VarSpace::At, 2264),
                &int_snapshot(&[7], &[1]),
            )
            .expect("reserve int");
        state.flush("thumb-unknown.sd").expect("flush");
        let bytes = std::fs::read(root.join("thumb-unknown.sd")).unwrap();
        let save = yu_format::yssd::YssdSave::parse(&bytes, b"thumb-unknown.sd").unwrap();
        assert!(
            save.entry(1).is_some(),
            "variable blocks must still be written"
        );
        assert!(
            save.entry(3).is_none(),
            "image blocks with unknown layouts must be skipped"
        );
        assert!(
            state
                .take_diags()
                .iter()
                .any(|d| d.code == code::IMAGE_LAYOUT),
            "skipping an image block must log sv.image.layout"
        );
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn official_0479_thumbnail_honours_descriptor_wh_offset() {
        let Some(dir) = std::env::var_os("YURIS_SAMPLE_SAVE0479") else {
            println!(
                "SKIP[yssd] YURIS_SAMPLE_SAVE0479 not set (official 0.479 save sample directory)"
            );
            return;
        };
        let path = PathBuf::from(dir).join("save00001.sd");
        let bytes = std::fs::read(&path).unwrap_or_else(|e| {
            panic!(
                "official 0.479 save00001.sd unreadable ({e}): {}",
                path.display()
            )
        });
        let root = temp_root("sv-official-thumb-0479");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(root.join("save00001.sd"), &bytes).unwrap();
        let mut state = SaveState::new(&root, false);
        let image = state.load_image("save00001.sd", 3).expect("DNO3");

        assert!(image.width > 0 && image.height > 0);
        assert_eq!(image.rgba.len(), (image.width * image.height * 4) as usize);
        let _ = std::fs::remove_dir_all(&root);
    }
}

#[test]
fn confined_path_accepts_cp932_projected_root() {
    let abs = std::env::current_dir()
        .expect("cwd")
        .join("target/tmp/v555-2-测试/save");
    let state = SaveState::new(abs.clone(), false);
    let visible = script_visible_root(&abs);
    assert_ne!(
        visible, abs,
        "test precondition: the root must contain Chinese unrepresentable in CP932"
    );
    let child = visible.join("save30001.sd");
    let got = state
        .confined_path(&child.to_string_lossy())
        .expect("script-visible projected prefixes must pass");
    assert_eq!(
        got,
        abs.join("save30001.sd"),
        "must map back to the real root for I/O"
    );

    let parent = visible
        .parent()
        .expect("the projected root has a parent directory");
    assert!(
        state.confined_path(&parent.to_string_lossy()).is_err(),
        "the parent of the projected root must be rejected"
    );
}

#[test]
fn confined_path_rejects_save_root_ancestor() {
    let abs = std::env::current_dir()
        .expect("cwd")
        .join("target/tmp/sv-confine-a/b/save");
    let state = SaveState::new(abs.clone(), false);
    let root = state.root.clone();
    assert!(
        root.is_absolute(),
        "test precondition: the save root must be absolute"
    );
    let parent = root
        .parent()
        .expect("the save root has a parent directory")
        .to_path_buf();

    state
        .confined_path(&root.to_string_lossy())
        .expect("the save root itself must pass");

    let child = root.join("save30001.sd");
    state
        .confined_path(&child.to_string_lossy())
        .expect("below the save root must pass");

    let err = state
        .confined_path(&parent.to_string_lossy())
        .expect_err("ancestors of the save root must be rejected");
    assert_eq!(
        err.code,
        code::PATH_ESCAPE,
        "ancestors must report PATH_ESCAPE"
    );
}

#[test]
fn mem_99999_pack_matches_official_layout() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-unit");
    let _ = std::fs::remove_dir_all(&root);
    let mut state = SaveState::new(&root, false);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::yssd::BlockCodec::Zlib);
    let snap = |vals: &[i64], dims: &[u32]| VarSnapshot {
        ty: ElemType::Int,
        dims: dims.to_vec(),
        data: vals.iter().map(|&v| Value::Int(v)).collect(),
    };

    state
        .reserve(7, VarRef::new(VarSpace::At, 0x0a43), &snap(&[11], &[]))
        .expect("reserve slot0");
    state.save_mem(0).expect("save slot0");
    state
        .reserve(7, VarRef::new(VarSpace::At, 0x0a43), &snap(&[33, 44], &[2]))
        .expect("reserve slot499");
    state.save_mem(499).expect("save slot499");

    state.pack_mem().expect("pack");
    let packed = state.packed_mem().expect("packed buffer");
    assert_eq!(&packed[0..4], &[0, 1, 0, 0], "header magic/version");
    let packed_total = u32::from_le_bytes(packed[4..8].try_into().unwrap());
    let unpacked_total = u32::from_le_bytes(packed[8..12].try_into().unwrap());
    assert_eq!(
        usize::try_from(packed_total).unwrap(),
        packed.len() - 12,
        "packed_total = actual entry region length"
    );

    let mut cursor = 12usize;
    let mut sum_packed = 0u64;
    let mut sum_unpacked = 0u64;
    for slot in 0..500u32 {
        let raw_len = u32::from_le_bytes(packed[cursor..cursor + 4].try_into().unwrap());
        cursor += 4;
        let comp_len = u32::from_le_bytes(packed[cursor..cursor + 4].try_into().unwrap());
        cursor += 4;
        sum_unpacked += 8 + u64::from(raw_len);
        sum_packed += 8 + u64::from(comp_len);
        if raw_len == 0 {
            assert_eq!(
                comp_len, 0,
                "empty slot {slot} must have compressed length 0"
            );
            continue;
        }
        let comp = &packed[cursor..cursor + usize::try_from(comp_len).unwrap()];
        cursor += comp.len();
        let raw = yu_format::yssd::zlib_decompress(comp, raw_len, b"mem-pack", slot)
            .expect("zlib payload");
        assert_eq!(
            &raw,
            state.mem_slot(slot).expect("saved slot"),
            "slot {slot} must unpack to the SAVE[MEM] container"
        );
    }
    assert_eq!(
        cursor,
        packed.len(),
        "the entry region must be exactly consumed"
    );
    assert_eq!(u64::from(packed_total), sum_packed);
    assert_eq!(u64::from(unpacked_total), sum_unpacked);
    assert!(
        packed_total < unpacked_total,
        "zlib compression must be smaller than the original"
    );
}

#[test]
fn mem_save_accepts_dno_zero() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-dno0");
    let mut state = SaveState::new(&root, false);
    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    state
        .reserve(0, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect("MEM DNO=0 must be accepted");
}

#[test]
fn dno_1024_is_ordinary_and_v555_rejects_duplicate_reservation() {
    let root = std::path::PathBuf::from("target/tmp/sv-dno1024-ordinary");
    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    let mut v555 = SaveState::new(&root, false);
    v555.set_duplicate_dno_error(true);
    v555.reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect("v555 ordinary DNO=1024 must be accepted (no 0x400 special case)");
    let err = v555
        .reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect_err("v555 duplicate reservation in one window must error");
    assert_eq!(err.code, code::ARG_RANGE);

    let mut legacy = SaveState::new(&root, false);
    legacy
        .reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect("in legacy versions 1024 is an ordinary block");
    legacy
        .reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect("legacy same-DNO still replaces");
}

#[test]
fn file_flush_preserves_existing_blocks_not_reserved() {
    let root = std::path::PathBuf::from("target/tmp/sv-preserve-blocks");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(root.join("save")).expect("create save dir");
    let old_dno4 = yu_format::yssd::encode_block_body(0, 1, 0x0a44, b"old-line");
    let old_dno1001 = yu_format::yssd::encode_block_body(0, 1, 0x0a45, b"old-info");
    let mut writer = yu_format::yssd::YssdWriter::new(0x1e0);
    writer.set_block(4, old_dno4.clone());
    writer.set_block(1001, old_dno1001);
    std::fs::write(root.join("save/kidoku.sd"), writer.build()).expect("seed");

    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    let mut state = SaveState::new(root.join("save"), true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::yssd::BlockCodec::Zlib);
    state
        .reserve(1001, VarRef::new(VarSpace::At, 0x0a45), &snap)
        .unwrap();
    state.flush("kidoku.sd").expect("flush");

    let bytes = std::fs::read(root.join("save/kidoku.sd")).expect("read");
    let save = yu_format::yssd::YssdSave::parse(&bytes, b"kidoku.sd").expect("parse");
    assert_eq!(
        save.entry(4).expect("DNO4 preserved").compressed,
        old_dno4[12..],
        "unreserved DNO=4 must be preserved byte for byte"
    );
    assert_eq!(save.entry(1001).expect("DNO1001").var_id, 0x0a45);
    assert_ne!(
        save.entry(1001).expect("DNO1001").compressed,
        yu_format::yssd::encode_block_body(0, 1, 0x0a45, b"old-info")[12..],
        "reserved blocks must be overwritten by the new snapshot"
    );
}

#[test]
fn mem_99999_pack_is_written_to_next_file_save_only() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-file");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::yssd::BlockCodec::Zlib);
    state
        .reserve(1, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .unwrap();
    state.save_mem(0).expect("save mem");
    state.pack_mem().expect("pack");
    let packed = state.packed_mem().expect("packed").to_vec();

    state.flush("save50001.sd").expect("player flush");
    let bytes = std::fs::read(root.join("save50001.sd")).expect("read");
    let save = yu_format::yssd::YssdSave::parse(&bytes, b"save50001").expect("parse");
    let entry = save.entry(1024).expect("DNO=1024");
    assert_eq!((entry.btype, entry.strict, entry.var_id), (0, 1, 0));
    assert_eq!(
        entry.compressed,
        packed[12..],
        "payload = block body minus the 12-byte header"
    );
    assert_eq!(
        entry.compressed.len() as u32,
        u32::from_le_bytes(packed[4..8].try_into().unwrap()),
        "block header clen = packed_total of the pack"
    );
    assert_eq!(
        entry.ulen,
        u32::from_le_bytes(packed[8..12].try_into().unwrap()),
        "block header ulen = unpacked_total of the pack"
    );

    state.flush("config.sd").expect("system flush");
    let bytes = std::fs::read(root.join("config.sd")).expect("read");
    let save = yu_format::yssd::YssdSave::parse(&bytes, b"config.sd").expect("parse");
    assert!(
        save.entry(1024).is_none(),
        "system saves must not carry a memory pack"
    );

    assert_eq!(
        save.entries.len(),
        0,
        "system saves must not inherit blocks from memory saves"
    );
}

#[test]
fn mem_pack_stages_dno_1024_and_rejects_later_reservation() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-dup");
    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    let mut state = SaveState::new(&root, false);
    state.set_duplicate_dno_error(true);
    state.pack_mem().expect("pack");
    let err = state
        .reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect_err("the pack staged 1024; an ordinary 1024 must report a duplicate");
    assert_eq!(err.code, code::ARG_RANGE);
}

#[test]
fn mem_pack_after_ordinary_1024_overwrites_pack_block() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-overwrite");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let snap = VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(7)],
    };
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::yssd::BlockCodec::Zlib);
    state.set_duplicate_dno_error(true);
    state
        .reserve(1024, VarRef::new(VarSpace::At, 0x0a43), &snap)
        .expect("ordinary 1024 first");
    state.pack_mem().expect("pack after");
    let packed = state.packed_mem().expect("packed").to_vec();
    state.flush("save00002.sd").expect("flush");
    let bytes = std::fs::read(root.join("save00002.sd")).expect("read");
    let save = yu_format::yssd::YssdSave::parse(&bytes, b"save00002").expect("parse");
    let entry = save.entry(1024).expect("DNO=1024");
    assert_eq!(
        entry.compressed,
        packed[12..],
        "a later pack must overwrite the ordinary 1024 block, not the ordinary snapshot"
    );
    let diags = state.take_diags();
    assert!(
        diags.iter().any(|d| d
            .detail
            .contains("memory pack overwrites DNO=1024 reserved in the same window")),
        "the overwrite must leave a trace (official is silent): {:?}",
        diags
    );
}

#[test]
fn mem_save_consumes_staged_pack() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-memsave");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::yssd::BlockCodec::Zlib);
    state.pack_mem().expect("pack");
    state
        .save_mem(5)
        .expect("SAVE[MEM=5] consumes the staged buffer");
    let mem_bytes = state.mem_slot(5).expect("memory slot");
    let mem_save = yu_format::yssd::YssdSave::parse(mem_bytes, b"mem5").expect("parse mem slot");
    assert!(
        mem_save.entry(1024).is_some(),
        "the memory slot container must carry the DNO=1024 pack from the current block buffer"
    );
    state.flush("save00003.sd").expect("flush");
    let bytes = std::fs::read(root.join("save00003.sd")).expect("read");
    let save = yu_format::yssd::YssdSave::parse(&bytes, b"save00003").expect("parse");
    assert!(
        save.entry(1024).is_none(),
        "MEM saves clear the block buffer; later file saves must not carry the pack"
    );
}

#[test]
fn save_end_discards_unflushed_pack() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-saveend");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::yssd::BlockCodec::Zlib);
    state.pack_mem().expect("pack");
    state.save_end();
    state.flush("save00004.sd").expect("flush after SAVEEND");
    let bytes = std::fs::read(root.join("save00004.sd")).expect("read");
    let save = yu_format::yssd::YssdSave::parse(&bytes, b"save00004").expect("parse");
    assert!(
        save.entry(1024).is_none(),
        "SAVEEND released the block buffer; the pack must not reach the next file save"
    );
}

#[test]
fn empty_mem_pack_is_4000_zero_bytes() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-empty");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let mut state = SaveState::new(&root, true);
    state.set_container_version(0x1e0);
    state.set_block_codec(yu_format::yssd::BlockCodec::Zlib);
    state.pack_mem().expect("pack");
    assert!(
        state.packed_mem().expect("packed")[12..]
            .iter()
            .all(|&b| b == 0),
        "the empty pack entry region must be 500*8 zero bytes"
    );
    state.flush("save50001.sd").expect("flush");
    let bytes = std::fs::read(root.join("save50001.sd")).expect("read");
    let save = yu_format::yssd::YssdSave::parse(&bytes, b"save50001").expect("parse");
    let entry = save.entry(1024).expect("DNO=1024");
    assert_eq!(entry.ulen, 4000);
    assert_eq!(entry.compressed.len(), 4000);
    assert!(entry.compressed.iter().all(|&b| b == 0));
}

#[test]
fn load_mem_pack_reads_official_500_slot_layout() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-pack-load");
    let _ = std::fs::remove_dir_all(&root);
    std::fs::create_dir_all(&root).expect("create root");
    let raw0 = b"slot0-container".to_vec();
    let raw499 = b"slot499-container".to_vec();
    let mut body = Vec::new();
    let mut packed_total = 0u32;
    let mut unpacked_total = 0u32;
    for slot in 0..500u32 {
        let raw = match slot {
            0 => Some(raw0.as_slice()),
            499 => Some(raw499.as_slice()),
            _ => None,
        };
        let (raw_len, comp) = match raw {
            Some(raw) => (
                u32::try_from(raw.len()).unwrap(),
                yu_format::yssd::zlib_compress_level1(raw),
            ),
            None => (0, Vec::new()),
        };
        let comp_len = u32::try_from(comp.len()).unwrap();
        packed_total += 8 + comp_len;
        unpacked_total += 8 + raw_len;
        body.extend_from_slice(&raw_len.to_le_bytes());
        body.extend_from_slice(&comp_len.to_le_bytes());
        body.extend_from_slice(&comp);
    }
    let mut packed = vec![0u8, 1, 0, 0];
    packed.extend_from_slice(&packed_total.to_le_bytes());
    packed.extend_from_slice(&unpacked_total.to_le_bytes());
    packed.extend_from_slice(&body);

    let mut writer = yu_format::yssd::YssdWriter::new(0x1e0);
    writer.set_block(1024, packed);
    std::fs::write(root.join("save70000.sd"), writer.build()).expect("write pack");

    let mut state = SaveState::new(&root, false);
    state.mem_slots.insert(90_001, b"high-slot".to_vec());
    state.load_mem_pack("save70000.sd").expect("load pack");
    assert_eq!(state.mem_slot(0), Some(raw0.as_slice()));
    assert_eq!(state.mem_slot(499), Some(raw499.as_slice()));
    assert_eq!(state.mem_slot(1), None, "empty slots must not create slots");
    assert_eq!(
        state.mem_slot(90_001),
        Some(b"high-slot".as_slice()),
        "the pack covers 0..499 only; high sparse slots are kept"
    );
    assert_eq!(state.mem_slots_len(), 3);
}

#[test]
#[ignore = "run manually with YURIS_OFFICIAL_SAVE=<official player .sd>"]
fn official_player_save_pack_loads() {
    let Ok(path) = std::env::var("YURIS_OFFICIAL_SAVE") else {
        eprintln!("skip: YURIS_OFFICIAL_SAVE not set");
        return;
    };
    let path = std::path::PathBuf::from(path);
    let root = path
        .parent()
        .expect("official save parent directory")
        .to_path_buf();
    let file = path
        .file_name()
        .expect("official save file name")
        .to_string_lossy()
        .into_owned();
    let bytes = std::fs::read(&path).expect("read official save");
    let save = yu_format::yssd::YssdSave::parse(&bytes, b"official").expect("parse");
    let official = save.entry(1024).expect("DNO=1024").compressed.clone();
    let mut state = SaveState::new(root, false);
    state.load_mem_pack(&file).expect("official 500-slot pack");
    let used: Vec<u32> = state
        .mem_slots
        .keys()
        .copied()
        .filter(|slot| *slot < 500)
        .collect();
    assert!(
        !used.is_empty(),
        "an official player save should have a non-empty memory slot"
    );
    for slot in used {
        let raw = state.mem_slot(slot).expect("slot");
        assert_eq!(
            &raw[..4],
            b"YSSD",
            "slot {slot} should be a complete YSSD container"
        );
    }

    state.pack_mem().expect("repack");
    let packed = state.packed_mem().expect("packed");
    assert_eq!(
        &packed[12..],
        official.as_slice(),
        "the repacked payload should be byte-identical to the official one"
    );
    assert_eq!(&packed[..4], &[0, 1, 0, 0]);
    assert_eq!(
        u32::from_le_bytes(packed[4..8].try_into().unwrap()),
        official.len() as u32,
        "packed_total"
    );
}

#[test]
#[ignore = "run manually with YURIS_OFFICIAL_SAVE=<official player .sd>"]
fn official_save_flush_preserves_all_blocks() {
    let Ok(path) = std::env::var("YURIS_OFFICIAL_SAVE") else {
        eprintln!("skip: YURIS_OFFICIAL_SAVE not set");
        return;
    };
    let path = std::path::PathBuf::from(path);
    let file = path
        .file_name()
        .expect("official save file name")
        .to_string_lossy()
        .into_owned();
    let bytes = std::fs::read(&path).expect("read official save");
    let save = yu_format::yssd::YssdSave::parse(&bytes, b"official").expect("parse");
    let tmp = std::path::PathBuf::from("target/tmp/sv-official-preserve");
    let _ = std::fs::remove_dir_all(&tmp);
    std::fs::create_dir_all(&tmp).expect("create tmp");
    std::fs::write(tmp.join(&file), &bytes).expect("seed");
    let mut state = SaveState::new(&tmp, true);
    state.flush(&file).expect("flush");
    let rewritten = std::fs::read(tmp.join(&file)).expect("read rewritten");
    let rewritten =
        yu_format::yssd::YssdSave::parse(&rewritten, b"rewritten").expect("parse rewritten");
    assert_eq!(
        rewritten.entries.len(),
        save.entries.len(),
        "the block count must not change"
    );
    for entry in &save.entries {
        let got = rewritten
            .entry(entry.dno)
            .unwrap_or_else(|| panic!("DNO={} lost", entry.dno));
        assert_eq!(
            (got.btype, got.strict, got.var_id),
            (entry.btype, entry.strict, entry.var_id),
            "the DNO={} block header must be preserved",
            entry.dno
        );
        assert_eq!(
            got.compressed, entry.compressed,
            "DNO={} payload must be preserved byte-for-byte",
            entry.dno
        );
    }
    let _ = std::fs::remove_dir_all(&tmp);
}

#[test]
#[ignore = "run manually with YURIS_OFFICIAL_SAVE=<official v555 player .sd>"]
fn official_v555_thumbnail_recompresses_byte_exact() {
    let Ok(path) = std::env::var("YURIS_OFFICIAL_SAVE") else {
        eprintln!("skip: YURIS_OFFICIAL_SAVE not set");
        return;
    };
    let bytes = std::fs::read(&path).expect("read official save");
    let save = yu_format::yssd::YssdSave::parse(&bytes, b"official").expect("parse");
    let Some(entry) = save.entry(3) else {
        eprintln!("skip: official save has no DNO=3 thumbnail");
        return;
    };
    let raw = entry.decompress(b"official").expect("decompress DNO=3");
    let a_len = u32::from_le_bytes(raw[0..4].try_into().unwrap()) as usize;
    if a_len != crate::image_block::LAYOUT_V555.descriptor_len {
        eprintln!("skip: DNO=3 descriptor A={a_len} is not v555 layout");
        return;
    }
    let body =
        yu_format::yssd::encode_block_body_zlib9(entry.btype, entry.strict, entry.var_id, &raw);
    assert_eq!(
        &body[12..],
        entry.compressed.as_slice(),
        "DNO=3 compressed stream must match official bytes exactly"
    );
}

#[test]
fn mem_save_roundtrips_container_without_disk() {
    let root = std::path::PathBuf::from("target/tmp/sv-mem-unit");
    let _ = std::fs::remove_dir_all(&root);
    let mut state = SaveState::new(&root, false);
    state.set_container_version(0x1e0);
    state
        .reserve(
            7,
            VarRef::new(VarSpace::At, 0x0a43),
            &VarSnapshot {
                ty: ElemType::Int,
                dims: vec![2],
                data: vec![Value::Int(11), Value::Int(22)],
            },
        )
        .expect("reserve");

    state.save_mem(90_001).expect("save mem");
    assert_eq!(state.mem_slots_len(), 1);
    assert!(!root.exists() || std::fs::read_dir(&root).unwrap().next().is_none());

    let bytes = state.mem_slot(90_001).expect("slot").to_vec();
    let save = yu_format::yssd::YssdSave::parse(&bytes, b"mem[90001]").expect("parse");
    assert_eq!(save.version, 0x1e0);
    assert_eq!(save.entries.len(), 1);
    assert_eq!(save.entry(7).expect("dno7").var_id, 0x0a43);

    let block = state.load_block_mem(90_001, 7).expect("load mem");
    assert_eq!(block.vars.len(), 1);
    assert_eq!(
        block.vars[0].snap.data,
        vec![Value::Int(11), Value::Int(22)]
    );

    let err = state.load_block_mem(90_002, 7).expect_err("missing");
    assert_eq!(err.code, code::MEM_MISSING);

    state.save_end();
    assert_eq!(state.reservations_len(), 0);
    assert_eq!(state.mem_slots_len(), 1);
}

#[test]
fn refresh_flushed_slot_updates_incrementally_and_falls_back_on_uppercase() {
    use crate::fs::{FsEntry, SaveFs, SaveFsHandle};
    use std::sync::atomic::{AtomicUsize, Ordering};
    use std::sync::{Arc, Mutex};

    struct CaseFoldFs {
        files: Mutex<BTreeMap<String, Vec<u8>>>,
        list_calls: Arc<AtomicUsize>,
    }

    impl CaseFoldFs {
        fn name(path: &Path) -> String {
            path.file_name()
                .and_then(|name| name.to_str())
                .unwrap_or_default()
                .to_ascii_lowercase()
        }
    }

    impl SaveFs for CaseFoldFs {
        fn read(&self, path: &Path) -> std::io::Result<Vec<u8>> {
            self.files
                .lock()
                .unwrap()
                .get(&Self::name(path))
                .cloned()
                .ok_or_else(|| std::io::Error::new(std::io::ErrorKind::NotFound, "missing"))
        }

        fn write(&self, path: &Path, bytes: &[u8]) -> std::io::Result<()> {
            self.files
                .lock()
                .unwrap()
                .insert(Self::name(path), bytes.to_vec());
            Ok(())
        }

        fn list(&self, _: &Path) -> std::io::Result<Vec<FsEntry>> {
            self.list_calls.fetch_add(1, Ordering::Relaxed);
            Ok(self
                .files
                .lock()
                .unwrap()
                .iter()
                .map(|(name, bytes)| FsEntry {
                    name: name.clone(),
                    size: bytes.len() as u64,
                    is_dir: false,
                })
                .collect())
        }

        fn copy(&self, from: &Path, to: &Path) -> std::io::Result<u64> {
            let bytes = self.read(from)?;
            let len = bytes.len() as u64;
            self.write(to, &bytes)?;
            Ok(len)
        }

        fn remove_file(&self, path: &Path) -> std::io::Result<()> {
            self.files.lock().unwrap().remove(&Self::name(path));
            Ok(())
        }

        fn remove_dir(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }

        fn create_dir_all(&self, _: &Path) -> std::io::Result<()> {
            Ok(())
        }

        fn exists(&self, path: &Path) -> bool {
            self.files.lock().unwrap().contains_key(&Self::name(path))
        }

        fn canonicalize(&self, path: &Path) -> Option<PathBuf> {
            Some(path.to_path_buf())
        }
    }

    let snap = |value| VarSnapshot {
        ty: ElemType::Int,
        dims: Vec::new(),
        data: vec![Value::Int(value)],
    };
    let list_calls = Arc::new(AtomicUsize::new(0));
    let fs = CaseFoldFs {
        files: Mutex::new(BTreeMap::new()),
        list_calls: Arc::clone(&list_calls),
    };
    let mut state = SaveState::with_fs(Path::new("/save"), true, SaveFsHandle::new(fs));
    state.set_container_version(0x1e0);
    state
        .reserve(1, VarRef::new(VarSpace::At, 1), &snap(10))
        .unwrap();
    state.flush("gsd.sd").unwrap();
    let initial_lists = list_calls.load(Ordering::Relaxed);

    state
        .reserve(2, VarRef::new(VarSpace::At, 2), &snap(20))
        .unwrap();
    state.flush("save0001.sd").unwrap();
    assert_eq!(list_calls.load(Ordering::Relaxed), initial_lists);
    assert_eq!(state.slots().count(), 2);

    state
        .reserve(2, VarRef::new(VarSpace::At, 2), &snap(99))
        .unwrap();
    state.flush("SAVE0001.SD").unwrap();
    assert_eq!(list_calls.load(Ordering::Relaxed), initial_lists + 1);
    assert_eq!(state.slots().count(), 2);
}
