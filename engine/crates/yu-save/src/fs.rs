use std::io;
use std::path::{Path, PathBuf};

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

#[cfg(target_os = "horizon")]
fn commit_save_device() -> io::Result<()> {
    yu_platform::horizon::commit_save_device().map_err(|result| {
        io::Error::other(format!("fsdevCommitDevice(save) failed: 0x{result:08x}"))
    })
}

#[cfg(not(target_os = "horizon"))]
fn commit_save_device() -> io::Result<()> {
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

   
   
    fn temp_root(tag: &str) -> PathBuf {
        let base = std::env::var_os("YURIS_TEST_TMP")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp")
            });
        base.join(tag)
    }

    #[test]
    fn native_lists_sorted_and_reports_dirs() {
        let root = temp_root("fs-port");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(root.join("sub")).unwrap();
        std::fs::write(root.join("b.sd"), b"bb").unwrap();
        std::fs::write(root.join("a.sd"), b"a").unwrap();

        let fs = NativeSaveFs;
        let entries = fs.list(&root).unwrap();
        let names: Vec<&str> = entries.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, vec!["a.sd", "b.sd", "sub"]);
        assert_eq!(entries[0].size, 1);
        assert!(entries[2].is_dir);
        assert_eq!(fs.read(&root.join("a.sd")).unwrap(), b"a");

        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn native_missing_is_not_found() {
        let fs = NativeSaveFs;
        let missing = temp_root("fs-port-missing").join("x.sd");
        assert_eq!(
            fs.read(&missing).unwrap_err().kind(),
            io::ErrorKind::NotFound
        );
        assert!(!fs.exists(&missing));
        assert!(fs.canonicalize(&missing).is_none());
    }

    #[test]
    fn read_prefix_reads_only_the_head() {
        let root = temp_root("fs-port-prefix");
        let _ = std::fs::remove_dir_all(&root);
        std::fs::create_dir_all(&root).unwrap();
        let path = root.join("head.sd");
        std::fs::write(&path, b"YSSD\x03\x00\x00\x00payload").unwrap();

        let fs = NativeSaveFs;
        assert_eq!(fs.read_prefix(&path, 8).unwrap(), b"YSSD\x03\x00\x00\x00");
       
        assert_eq!(fs.read_prefix(&path, 4096).unwrap().len(), 15);

        let _ = std::fs::remove_dir_all(&root);
    }
}
