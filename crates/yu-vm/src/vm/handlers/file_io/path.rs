use crate::vm::Vm;

impl Vm {
    pub(crate) fn cg_file_exists(&self, bytes: &[u8]) -> bool {
        let exists = |key: &[u8]| {
            yu_vfs::LookupKey::new(key)
                .is_ok_and(|k| self.src.exists(&k) || self.aux.as_ref().is_some_and(|aux| aux.exists(&k)))
        };
        if exists(bytes) {
            return true;
        }

        if bytes.iter().rev().take(5).any(|b| *b == b'.') {
            return false;
        }
        let order: Vec<u8> = self
            .tables()
            .boot
            .config
            .image_ext_order
            .iter()
            .copied()
            .take_while(|c| *c != 0)
            .collect();
        let order = if order.is_empty() { vec![1, 2, 3, 4] } else { order };
        let mut exts: Vec<&'static str> = Vec::new();
        for code in order {
            let Some(ext) = yu_format::image::extension(code) else {
                continue;
            };

            exts.push(ext.trim_start_matches('.'));
        }

        if !exts.contains(&"webp") {
            exts.push("webp");
        }
        for ext in exts {
            let mut key = bytes.to_vec();
            key.push(b'.');
            key.extend_from_slice(ext.as_bytes());
            if exists(&key) {
                return true;
            }
        }
        false
    }

    pub(crate) fn resolve_file_path(&self, path: &[u8]) -> Option<std::path::PathBuf> {
        self.env.save_root_path(path)
    }

    pub(crate) fn file_association(&self, _path: &std::path::Path) -> Option<Vec<u8>> {
        Some(Vec::new())
    }
}

impl Vm {
    pub(crate) fn save_root_fs_exists(&self, path: &[u8]) -> bool {
        self.env.save_root_path(path).is_some_and(|p| p.exists())
    }
}
