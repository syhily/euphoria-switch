use std::collections::BTreeMap;
use std::path::Path;
use std::path::PathBuf;

use yu_model::event::VarSnapshot;
use yu_model::value::ElemType;
use yu_model::value::Value;
use yu_model::value::VarRef;
use yu_model::value::VarSpace;
use yu_save::state::SaveState;

#[test]
fn refresh_flushed_slot_updates_incrementally_and_falls_back_on_uppercase() {
    use std::sync::Arc;
    use std::sync::Mutex;
    use std::sync::atomic::AtomicUsize;
    use std::sync::atomic::Ordering;

    use yu_save::fs::FsEntry;
    use yu_save::fs::SaveFs;
    use yu_save::fs::SaveFsHandle;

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
            self.files.lock().unwrap().insert(Self::name(path), bytes.to_vec());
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
    state.reserve(1, VarRef::new(VarSpace::At, 1), &snap(10)).unwrap();
    state.flush("gsd.sd").unwrap();
    let initial_lists = list_calls.load(Ordering::Relaxed);

    state.reserve(2, VarRef::new(VarSpace::At, 2), &snap(20)).unwrap();
    state.flush("save0001.sd").unwrap();
    assert_eq!(list_calls.load(Ordering::Relaxed), initial_lists);
    assert_eq!(state.slots().count(), 2);

    state.reserve(2, VarRef::new(VarSpace::At, 2), &snap(99)).unwrap();
    state.flush("SAVE0001.SD").unwrap();
    assert_eq!(list_calls.load(Ordering::Relaxed), initial_lists + 1);
    assert_eq!(state.slots().count(), 2);
}
