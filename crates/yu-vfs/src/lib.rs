#![allow(clippy::result_large_err)]

pub mod codec;
pub mod dir;
pub mod encoding;
pub mod key;
pub mod mem;
pub mod mount;
pub mod ypf;

use std::collections::BTreeMap;
use std::collections::BTreeSet;

pub use codec::Codec;
pub use dir::DirSource;
pub use encoding::Decision as EncodingDecision;
pub use encoding::TextEncoding;
pub use encoding::detect as detect_encoding;
pub use key::LookupKey;
pub use key::normalize_component;
pub use key::split_components;
pub use mem::MemSource;
pub use mem::SharedMem;
pub use mount::Mount;
pub use ypf::ChecksumPolicy;
pub use ypf::YpfDialect;
pub use ypf::YpfEntryInfo;
pub use ypf::YpfHeader;
pub use ypf::YpfParseStats;
pub use ypf::YpfSource;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;

#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub enum EntryKind {
    File,
    Dir,
}

impl EntryKind {
    pub const fn as_str(self) -> &'static str {
        match self {
            EntryKind::File => "file",
            EntryKind::Dir => "dir",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Entry {
    pub name: Vec<u8>,
    pub kind: EntryKind,
    pub size: Option<u64>,
}

pub trait DataSource: Send + Sync {
    fn open(&self, path: &LookupKey) -> Result<Vec<u8>, Diag>;

    fn open_prefix(&self, path: &LookupKey, max: usize) -> Result<Vec<u8>, Diag> {
        let mut bytes = self.open(path)?;
        bytes.truncate(max);
        Ok(bytes)
    }

    fn open_range(&self, path: &LookupKey, offset: u64, len: usize) -> Result<Vec<u8>, Diag> {
        let bytes = self.open(path)?;
        let start = usize::try_from(offset).unwrap_or(bytes.len()).min(bytes.len());
        let end = start.saturating_add(len).min(bytes.len());
        Ok(bytes[start..end].to_vec())
    }

    fn file_len(&self, _path: &LookupKey) -> Option<u64> {
        None
    }

    fn exists(&self, path: &LookupKey) -> bool;

    fn list(&self, path: &LookupKey) -> Result<Vec<Entry>, Diag>;

    fn source_name(&self) -> &str;
}

pub fn missing(path: &LookupKey, source: &str) -> Diag {
    Diag::recoverable(code::vfs::MISSING, Boundary::Data)
        .at_data(path.as_bytes().to_vec(), 0)
        .with_detail(format!("{source}: entry not found"))
}

pub fn not_dir(path: &LookupKey, source: &str) -> Diag {
    Diag::recoverable(code::vfs::NOT_DIR, Boundary::Data)
        .at_data(path.as_bytes().to_vec(), 0)
        .with_detail(format!("{source}: path is a file"))
}

pub(crate) fn collision(path: &LookupKey, source: &str, detail: impl Into<String>) -> Diag {
    Diag::fatal(code::vfs::PATH_COLLISION, Boundary::Data)
        .at_data(path.as_bytes().to_vec(), 0)
        .with_detail(format!("{source}: {}", detail.into()))
}

#[derive(Default)]
pub struct DirTree {
    children: BTreeMap<LookupKey, BTreeMap<Vec<u8>, Entry>>,

    child_order: BTreeMap<LookupKey, Vec<Vec<u8>>>,
    dirs: BTreeSet<LookupKey>,
    files: BTreeSet<LookupKey>,
}

impl DirTree {
    pub fn new() -> Self {
        let mut tree = Self::default();
        tree.dirs.insert(LookupKey::root());
        tree
    }

    pub(crate) fn insert_dir(&mut self, path: &LookupKey) -> Result<(), Diag> {
        if path.is_root() || self.dirs.contains(path) {
            return Ok(());
        }
        if self.files.contains(path) {
            return Err(collision(
                path,
                "dir-tree",
                "same normalized path is both file and directory",
            ));
        }
        let parent = path.parent().unwrap_or_else(LookupKey::root);
        self.insert_dir(&parent)?;
        let name = path
            .file_name()
            .map(|n| n.to_vec())
            .ok_or_else(|| collision(path, "dir-tree", "directory has no name"))?;
        self.dirs.insert(path.clone());
        self.children.entry(parent.clone()).or_default().insert(
            name.clone(),
            Entry {
                name: name.clone(),
                kind: EntryKind::Dir,
                size: None,
            },
        );
        Self::note_child_order(&mut self.child_order, parent, name);
        Ok(())
    }

    pub fn insert_file(&mut self, path: &LookupKey, size: u64) -> Result<(), Diag> {
        if self.dirs.contains(path) && !path.is_root() {
            return Err(collision(
                path,
                "dir-tree",
                "same normalized path is both file and directory",
            ));
        }
        let parent = path.parent().unwrap_or_else(LookupKey::root);

        self.insert_dir(&parent)?;
        let name = path
            .file_name()
            .map(|n| n.to_vec())
            .ok_or_else(|| collision(path, "dir-tree", "file has no name"))?;
        self.files.insert(path.clone());
        self.children.entry(parent.clone()).or_default().insert(
            name.clone(),
            Entry {
                name: name.clone(),
                kind: EntryKind::File,
                size: Some(size),
            },
        );
        Self::note_child_order(&mut self.child_order, parent, name);
        Ok(())
    }

    fn note_child_order(order: &mut BTreeMap<LookupKey, Vec<Vec<u8>>>, parent: LookupKey, name: Vec<u8>) {
        let names = order.entry(parent).or_default();
        if !names.contains(&name) {
            names.push(name);
        }
    }

    pub fn list(&self, path: &LookupKey, source: &str) -> Result<Vec<Entry>, Diag> {
        if self.files.contains(path) {
            return Err(not_dir(path, source));
        }
        if !self.dirs.contains(path) {
            return Err(missing(path, source));
        }
        let Some(children) = self.children.get(path) else {
            return Ok(Vec::new());
        };
        let Some(order) = self.child_order.get(path) else {
            return Ok(children.values().cloned().collect());
        };
        Ok(order.iter().filter_map(|name| children.get(name).cloned()).collect())
    }
}
