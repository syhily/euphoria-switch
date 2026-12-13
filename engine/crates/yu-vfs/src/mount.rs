use crate::{missing, not_dir, Codec, DataSource, Entry, LookupKey};
use yu_log::Diag;

pub struct Mount {
    codec: Codec,
    sources: Vec<Box<dyn DataSource>>,
}

impl Mount {
    pub fn new(codec: Codec) -> Self {
        Self {
            codec,
            sources: Vec::new(),
        }
    }

    pub fn push(&mut self, source: Box<dyn DataSource>) {
        self.sources.push(source);
    }

    pub fn codec(&self) -> Codec {
        self.codec
    }

    pub fn sources(&self) -> &[Box<dyn DataSource>] {
        &self.sources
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
                Err(diag) if diag.code == yu_log::code::vfs::NOT_DIR => {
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

#[cfg(test)]
mod tests {
    use super::*;
    use crate::MemSource;

    fn mem(files: &[(&[u8], &[u8])]) -> Box<dyn DataSource> {
        let mut source = MemSource::new(Codec::Cp932);
        for (path, bytes) in files {
            source.insert(path, bytes.to_vec()).unwrap();
        }
        Box::new(source)
    }

    #[test]
    fn later_source_overrides_earlier() {
        let mut mount = Mount::new(Codec::Cp932);
        mount.push(mem(&[(b"a.txt", b"base"), (b"only_base.txt", b"b")]));
        mount.push(mem(&[(b"a.txt", b"update"), (b"only_update.txt", b"u")]));

        assert_eq!(mount.open_path(b"a.txt").unwrap(), b"update");
        assert_eq!(mount.open_path(b"only_base.txt").unwrap(), b"b");
        assert_eq!(mount.open_path(b"only_update.txt").unwrap(), b"u");
        let key = LookupKey::new(b"a.txt", Codec::Cp932).unwrap();
        assert_eq!(mount.open_range(&key, 1, 3).unwrap(), b"pda");
        assert_eq!(mount.file_len(&key), Some(6));

        let root = mount.list_path(b"").unwrap();
        let names: Vec<&[u8]> = root.iter().map(|e| e.name.as_slice()).collect();
        assert_eq!(
            names,
            vec![b"a.txt".as_slice(), b"only_base.txt", b"only_update.txt"]
        );

        assert_eq!(root[0].size, Some(6));
    }

    #[test]
    fn open_prefix_uses_source_prefix_path() {
        struct PrefixSource;
        impl DataSource for PrefixSource {
            fn open(&self, _: &LookupKey) -> Result<Vec<u8>, Diag> {
                panic!("Mount::open_prefix fell back to full open")
            }

            fn open_prefix(&self, _: &LookupKey, max: usize) -> Result<Vec<u8>, Diag> {
                Ok(b"prefix"[..max].to_vec())
            }

            fn exists(&self, _: &LookupKey) -> bool {
                true
            }

            fn list(&self, path: &LookupKey) -> Result<Vec<Entry>, Diag> {
                Err(missing(path, "prefix-test"))
            }

            fn source_name(&self) -> &str {
                "prefix-test"
            }
        }

        let mut mount = Mount::new(Codec::Cp932);
        mount.push(Box::new(PrefixSource));
        let key = LookupKey::new(b"asset.bin", Codec::Cp932).unwrap();
        assert_eq!(mount.open_prefix(&key, 4).unwrap(), b"pref");
    }

    #[test]
    fn missing_uses_recoverable_code() {
        let mut mount = Mount::new(Codec::Cp932);
        mount.push(mem(&[(b"a.txt", b"a")]));
        let diag = mount.open_path(b"nope.txt").unwrap_err();
        assert_eq!(diag.code, yu_log::code::vfs::MISSING);
        assert!(!mount.exists_path(b"nope.txt"));
    }

    #[test]
    fn upper_file_shadows_lower_directory() {
        let mut mount = Mount::new(Codec::Cp932);
        mount.push(mem(&[(b"a/b.txt", b"inner")]));
        mount.push(mem(&[(b"a", b"file")]));
        let a = LookupKey::new(b"a", Codec::Cp932).unwrap();
        let diag = mount.list(&a).unwrap_err();
        assert_eq!(diag.code, yu_log::code::vfs::NOT_DIR);
        assert_eq!(mount.open_path(b"a").unwrap(), b"file");
    }

    #[test]
    fn upper_directory_shadows_lower_file() {
        let mut mount = Mount::new(Codec::Cp932);
        mount.push(mem(&[(b"a", b"file")]));
        mount.push(mem(&[(b"a/b.txt", b"inner")]));
        let a = LookupKey::new(b"a", Codec::Cp932).unwrap();
        let entries = mount.list(&a).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(entries[0].name, b"b.txt");
    }
}
