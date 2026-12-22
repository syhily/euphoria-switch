use yu_diag::Diag;
use yu_format::Codec;

use crate::DataSource;
use crate::Entry;
use crate::LookupKey;
use crate::missing;
use crate::not_dir;

enum MountSource {
    Owned(Box<dyn DataSource>),
    Shared(std::sync::Arc<dyn DataSource>),
}

impl std::ops::Deref for MountSource {
    type Target = dyn DataSource + 'static;

    fn deref(&self) -> &Self::Target {
        match self {
            Self::Owned(source) => source.as_ref(),
            Self::Shared(source) => source.as_ref(),
        }
    }
}

pub struct Mount {
    codec: Codec,
    sources: Vec<MountSource>,
}

impl Mount {
    pub fn new(codec: Codec) -> Self {
        Self {
            codec,
            sources: Vec::new(),
        }
    }

    pub fn push(&mut self, source: Box<dyn DataSource>) {
        self.sources.push(MountSource::Owned(source));
    }

    pub fn push_shared(&mut self, source: std::sync::Arc<dyn DataSource>) {
        self.sources.push(MountSource::Shared(source));
    }

    pub fn codec(&self) -> Codec {
        self.codec
    }

    pub fn is_empty(&self) -> bool {
        self.sources.is_empty()
    }

    pub fn open_path(&self, raw: &[u8]) -> Result<Vec<u8>, Diag> {
        let key = LookupKey::new(raw, self.codec)?;
        DataSource::open(self, &key)
    }

    pub fn exists_path(&self, raw: &[u8]) -> bool {
        match LookupKey::new(raw, self.codec) {
            Ok(key) => DataSource::exists(self, &key),
            Err(_) => false,
        }
    }

    pub fn list_path(&self, raw: &[u8]) -> Result<Vec<Entry>, Diag> {
        let key = LookupKey::new(raw, self.codec)?;
        DataSource::list(self, &key)
    }
}

impl DataSource for Mount {
    fn open(&self, path: &LookupKey) -> Result<Vec<u8>, Diag> {
        for source in self.sources.iter().rev() {
            match source.open(path) {
                Ok(bytes) => return Ok(bytes),
                Err(diag) if diag.is_missing() => continue,
                Err(diag) => return Err(diag),
            }
        }
        Err(missing(path, self.source_name()))
    }

    fn open_prefix(&self, path: &LookupKey, max: usize) -> Result<Vec<u8>, Diag> {
        for source in self.sources.iter().rev() {
            match source.open_prefix(path, max) {
                Ok(bytes) => return Ok(bytes),
                Err(diag) if diag.is_missing() => continue,
                Err(diag) => return Err(diag),
            }
        }
        Err(missing(path, self.source_name()))
    }

    fn open_range(&self, path: &LookupKey, offset: u64, len: usize) -> Result<Vec<u8>, Diag> {
        for source in self.sources.iter().rev() {
            match source.open_range(path, offset, len) {
                Ok(bytes) => return Ok(bytes),
                Err(diag) if diag.is_missing() => continue,
                Err(diag) => return Err(diag),
            }
        }
        Err(missing(path, self.source_name()))
    }

    fn file_len(&self, path: &LookupKey) -> Option<u64> {
        for source in self.sources.iter().rev() {
            if source.exists(path) {
                return source.file_len(path);
            }
        }
        None
    }

    fn exists(&self, path: &LookupKey) -> bool {
        self.sources.iter().rev().any(|s| s.exists(path))
    }

    fn list(&self, path: &LookupKey) -> Result<Vec<Entry>, Diag> {
        let mut dir_sources = Vec::new();
        let mut saw_dir = false;

        for source in self.sources.iter().rev() {
            match source.list(path) {
                Ok(entries) => {
                    saw_dir = true;
                    dir_sources.push(entries);
                }
                Err(diag) if diag.code == yu_diag::code::vfs::NOT_DIR => {
                    if !saw_dir {
                        return Err(not_dir(path, self.source_name()));
                    }
                }
                Err(diag) if diag.is_missing() => continue,
                Err(diag) => return Err(diag),
            }
        }
        if !saw_dir {
            return Err(missing(path, self.source_name()));
        }

        let mut merged: Vec<Entry> = Vec::new();
        let mut at: std::collections::BTreeMap<Vec<u8>, usize> = Default::default();
        for entries in dir_sources.into_iter().rev() {
            for entry in entries {
                match at.get(&entry.name) {
                    Some(&i) => merged[i] = entry,
                    None => {
                        at.insert(entry.name.clone(), merged.len());
                        merged.push(entry);
                    }
                }
            }
        }
        Ok(merged)
    }

    fn source_name(&self) -> &str {
        "mount"
    }
}
