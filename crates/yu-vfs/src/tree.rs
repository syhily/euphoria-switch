use std::collections::BTreeMap;
use std::collections::BTreeSet;

use yu_diag::Diag;

use crate::collision;
use crate::key::LookupKey;
use crate::missing;
use crate::not_dir;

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
