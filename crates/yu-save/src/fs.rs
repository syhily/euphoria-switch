use std::io;
use std::path::Path;
use std::path::PathBuf;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct FsEntry {
    pub name: String,
    pub size: u64,
    pub is_dir: bool,
}

pub trait SaveFs: Send + Sync {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>>;

    fn read_prefix(&self, path: &Path, max: usize) -> io::Result<Vec<u8>> {
        let bytes = self.read(path)?;
        Ok(bytes[..bytes.len().min(max)].to_vec())
    }
    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()>;

    fn list(&self, dir: &Path) -> io::Result<Vec<FsEntry>>;
    fn copy(&self, from: &Path, to: &Path) -> io::Result<u64>;
    fn remove_file(&self, path: &Path) -> io::Result<()>;
    fn remove_dir(&self, path: &Path) -> io::Result<()>;
    fn create_dir_all(&self, path: &Path) -> io::Result<()>;
    fn exists(&self, path: &Path) -> bool;

    fn canonicalize(&self, path: &Path) -> Option<PathBuf>;
}

#[derive(Clone)]
pub struct SaveFsHandle(pub std::sync::Arc<dyn SaveFs>);

impl std::fmt::Debug for SaveFsHandle {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.write_str("SaveFsHandle")
    }
}

impl std::ops::Deref for SaveFsHandle {
    type Target = dyn SaveFs;

    fn deref(&self) -> &Self::Target {
        self.0.as_ref()
    }
}

impl SaveFsHandle {
    pub fn new(fs: impl SaveFs + 'static) -> Self {
        Self(std::sync::Arc::new(fs))
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct NativeSaveFs;

impl SaveFs for NativeSaveFs {
    fn read(&self, path: &Path) -> io::Result<Vec<u8>> {
        std::fs::read(path)
    }

    fn read_prefix(&self, path: &Path, max: usize) -> io::Result<Vec<u8>> {
        use std::io::Read;

        let mut head = vec![0u8; max];
        let mut file = std::fs::File::open(path)?;
        let mut filled = 0usize;
        while filled < max {
            match file.read(&mut head[filled..])? {
                0 => break,
                n => filled += n,
            }
        }
        head.truncate(filled);
        Ok(head)
    }

    fn write(&self, path: &Path, bytes: &[u8]) -> io::Result<()> {
        std::fs::write(path, bytes)?;
        commit_save_device()
    }

    fn list(&self, dir: &Path) -> io::Result<Vec<FsEntry>> {
        let mut entries = Vec::new();
        for entry in std::fs::read_dir(dir)? {
            let entry = entry?;
            let Ok(name) = entry.file_name().into_string() else {
                continue;
            };
            let meta = match entry.metadata() {
                Ok(meta) => meta,
                Err(_) => continue,
            };
            entries.push(FsEntry {
                name,
                size: meta.len(),
                is_dir: meta.is_dir(),
            });
        }
        entries.sort_by(|a, b| a.name.cmp(&b.name));
        Ok(entries)
    }

    fn copy(&self, from: &Path, to: &Path) -> io::Result<u64> {
        let copied = std::fs::copy(from, to)?;
        commit_save_device()?;
        Ok(copied)
    }

    fn remove_file(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_file(path)?;
        commit_save_device()
    }

    fn remove_dir(&self, path: &Path) -> io::Result<()> {
        std::fs::remove_dir(path)?;
        commit_save_device()
    }

    fn create_dir_all(&self, path: &Path) -> io::Result<()> {
        if path.is_dir() {
            return Ok(());
        }
        std::fs::create_dir_all(path)?;
        commit_save_device()
    }

    fn exists(&self, path: &Path) -> bool {
        path.exists()
    }

    fn canonicalize(&self, path: &Path) -> Option<PathBuf> {
        path.canonicalize().ok()
    }
}

pub fn migrate_missing_save_files(save_dir: &Path, legacy_dir: &Path) -> io::Result<usize> {
    let mut copied = 0usize;
    let entries = match std::fs::read_dir(legacy_dir) {
        Ok(entries) => entries,
        Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(0),
        Err(error) => return Err(error),
    };
    std::fs::create_dir_all(save_dir)?;
    for entry in entries {
        let entry = entry?;
        if !entry.file_type()?.is_file() {
            continue;
        }
        let file_name = entry.file_name();
        let is_sd = entry
            .path()
            .extension()
            .is_some_and(|ext| ext.eq_ignore_ascii_case("sd"));
        if !is_sd {
            continue;
        }
        let destination = save_dir.join(&file_name);
        if destination.exists() {
            continue;
        }
        let temp = save_dir.join(format!(".{}.tmp", file_name.to_string_lossy()));
        std::fs::copy(entry.path(), &temp)?;
        if let Err(error) = std::fs::rename(&temp, &destination) {
            let _ = std::fs::remove_file(&temp);
            if destination.exists() {
                continue;
            }
            return Err(error);
        }
        commit_save_device()?;
        copied += 1;
    }
    Ok(copied)
}

#[cfg(target_os = "horizon")]
fn commit_save_device() -> io::Result<()> {
    crate::horizon::commit_save_device()
        .map_err(|result| io::Error::other(format!("fsdevCommitDevice(save) failed: 0x{result:08x}")))
}

#[cfg(not(target_os = "horizon"))]
fn commit_save_device() -> io::Result<()> {
    Ok(())
}
