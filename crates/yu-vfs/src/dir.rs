use std::collections::HashMap;
use std::fs;
use std::io;
use std::path::Component;
use std::path::Path;
use std::path::PathBuf;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;
use yu_format::source::ReadSeek;

use crate::DataSource;
use crate::DirTree;
use crate::Entry;
use crate::LookupKey;
use crate::missing;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct DirSkip {
    pub path: String,
    pub reason: &'static str,
}

pub struct DirSource {
    root: PathBuf,
    files: HashMap<LookupKey, PathBuf>,
    tree: DirTree,
    skipped: Vec<DirSkip>,
}

impl DirSource {
    pub fn open(root: impl AsRef<Path>) -> Result<Self, Diag> {
        Self::open_with_filter(root, &|_: &Path, _: bool| false)
    }

    pub fn open_with_filter<F>(root: impl AsRef<Path>, exclude: &F) -> Result<Self, Diag>
    where
        F: Fn(&Path, bool) -> bool,
    {
        let root = root.as_ref().to_path_buf();
        let meta = fs::symlink_metadata(&root).map_err(|e| io_error(&root, e))?;
        if !meta.is_dir() {
            return Err(Diag::fatal(code::vfs::IO, Boundary::Data)
                .at_data(path_bytes(&root), 0)
                .with_detail("DirSource root is not a directory"));
        }
        let mut source = Self {
            root: root.clone(),
            files: Default::default(),
            tree: DirTree::new(),
            skipped: Vec::new(),
        };
        source.walk(&root, exclude)?;
        Ok(source)
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    pub fn skipped(&self) -> &[DirSkip] {
        &self.skipped
    }

    fn walk<F>(&mut self, dir: &Path, exclude: &F) -> Result<(), Diag>
    where
        F: Fn(&Path, bool) -> bool,
    {
        let mut entries: Vec<_> = fs::read_dir(dir)
            .map_err(|e| io_error(dir, e))?
            .collect::<Result<Vec<_>, _>>()
            .map_err(|e| io_error(dir, e))?;
        entries.sort_by_key(|entry| entry.file_name());

        for entry in entries {
            let path = entry.path();
            let entry_type = entry.file_type().map_err(|e| io_error(&path, e))?;
            let rel = match path.strip_prefix(&self.root) {
                Ok(rel) => rel.to_path_buf(),
                Err(_) => {
                    return Err(Diag::fatal(code::vfs::IO, Boundary::Data)
                        .at_data(path_bytes(&path), 0)
                        .with_detail("walked path escaped the DirSource root"));
                }
            };
            if exclude(rel.as_path(), entry_type.is_dir()) {
                continue;
            }
            let Some(raw_key) = self.relative_key(&rel) else {
                continue;
            };

            if entry_type.is_symlink() {
                self.skipped.push(DirSkip {
                    path: rel.to_string_lossy().into_owned(),
                    reason: "symlink",
                });
                continue;
            }
            if entry_type.is_dir() {
                let key = LookupKey::new(&raw_key)?;
                self.tree.insert_dir(&key)?;
                self.walk(&path, exclude)?;
            } else if entry_type.is_file() {
                let meta = fs::symlink_metadata(&path).map_err(|e| io_error(&path, e))?;
                if meta.file_type().is_symlink() {
                    self.skipped.push(DirSkip {
                        path: rel.to_string_lossy().into_owned(),
                        reason: "symlink",
                    });
                    continue;
                }
                let key = LookupKey::new(&raw_key)?;
                let size = meta.len();
                self.tree.insert_file(&key, size)?;
                self.files.insert(key, path);
            } else {
                self.skipped.push(DirSkip {
                    path: rel.to_string_lossy().into_owned(),
                    reason: "not_a_regular_file",
                });
            }
        }
        Ok(())
    }

    fn relative_key(&mut self, rel: &Path) -> Option<Vec<u8>> {
        let mut bytes = Vec::new();
        for component in rel.components() {
            let Component::Normal(name) = component else {
                self.skipped.push(DirSkip {
                    path: rel.to_string_lossy().into_owned(),
                    reason: "non_normal_component",
                });
                return None;
            };
            let Some(text) = name.to_str() else {
                self.skipped.push(DirSkip {
                    path: rel.to_string_lossy().into_owned(),
                    reason: "non_utf8_name",
                });
                return None;
            };
            let encoded = if text.is_ascii() {
                text.as_bytes().to_vec()
            } else {
                match yu_format::codec::encode(text, &[]) {
                    Ok(encoded) => encoded,
                    Err(_) => {
                        self.skipped.push(DirSkip {
                            path: rel.to_string_lossy().into_owned(),
                            reason: "unencodable_name",
                        });
                        return None;
                    }
                }
            };
            if !bytes.is_empty() {
                bytes.push(b'/');
            }
            bytes.extend_from_slice(&encoded);
        }
        if bytes.is_empty() { None } else { Some(bytes) }
    }
}

impl DataSource for DirSource {
    fn open(&self, path: &LookupKey) -> Result<Vec<u8>, Diag> {
        let Some(real) = self.files.get(path) else {
            return Err(missing(path, self.source_name()));
        };
        fs::read(real).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                missing(path, self.source_name())
            } else {
                io_error(real, e)
            }
        })
    }

    fn open_prefix(&self, path: &LookupKey, max: usize) -> Result<Vec<u8>, Diag> {
        self.open_range(path, 0, max)
    }

    fn open_range(&self, path: &LookupKey, offset: u64, len: usize) -> Result<Vec<u8>, Diag> {
        use std::io::Read;
        use std::io::Seek;
        use std::io::SeekFrom;

        let Some(real) = self.files.get(path) else {
            return Err(missing(path, self.source_name()));
        };
        if len == 0 {
            return Ok(Vec::new());
        }
        let mut file = fs::File::open(real).map_err(|e| {
            if e.kind() == io::ErrorKind::NotFound {
                missing(path, self.source_name())
            } else {
                io_error(real, e)
            }
        })?;
        let size = file.metadata().map_err(|e| io_error(real, e))?.len();
        if offset >= size {
            return Ok(Vec::new());
        }
        let want = (size - offset).min(len as u64) as usize;
        file.seek(SeekFrom::Start(offset)).map_err(|e| io_error(real, e))?;
        let mut bytes = vec![0u8; want];
        file.read_exact(&mut bytes).map_err(|e| io_error(real, e))?;
        Ok(bytes)
    }

    fn file_len(&self, path: &LookupKey) -> Option<u64> {
        fs::metadata(self.files.get(path)?).ok().map(|metadata| metadata.len())
    }

    fn open_reader(&self, path: &LookupKey) -> Option<Box<dyn ReadSeek>> {
        let real = self.files.get(path)?;
        let file = fs::File::open(real).ok()?;
        Some(Box::new(file))
    }

    fn exists(&self, path: &LookupKey) -> bool {
        self.files.contains_key(path)
    }

    fn list(&self, path: &LookupKey) -> Result<Vec<Entry>, Diag> {
        self.tree.list(path, self.source_name())
    }

    fn source_name(&self) -> &str {
        "dir"
    }
}

fn io_error(path: &Path, error: io::Error) -> Diag {
    Diag::fatal(code::vfs::IO, Boundary::Data)
        .at_data(path_bytes(path), 0)
        .with_detail(error.to_string())
}

fn path_bytes(path: &Path) -> Vec<u8> {
    path.to_string_lossy().as_bytes().to_vec()
}
