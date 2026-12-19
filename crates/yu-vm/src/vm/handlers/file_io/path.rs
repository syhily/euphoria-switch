use crate::vm::Vm;
impl Vm {
    pub(crate) fn cg_file_exists(&self, bytes: &[u8]) -> bool {
        let exists = |key: &[u8]| {
            yu_vfs::LookupKey::new(key, yu_vfs::Codec::Cp932)
                .ok()
                .is_some_and(|k| self.src.exists(&k) || self.aux.as_ref().is_some_and(|aux| aux.exists(&k)))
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
        let v500 = self.tables().boot.yscm.version == 500;
        let mut exts: Vec<&'static str> = Vec::new();
        for code in order {
            let Some(ext) = yu_format::image::ext::extension(code, v500) else {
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
        self.save_root_path(path)
    }

    pub(crate) fn disk_dir_exists(&self, path: &[u8]) -> bool {
        let decoded = yu_format::Codec::Cp932
            .decode(path, path)
            .unwrap_or_else(|_| String::from_utf8_lossy(path).into_owned());
        let text = decoded.replace('\\', "/");
        if text.is_empty() || text.split('/').any(|c| c == "..") {
            return false;
        }
        let candidate = std::path::Path::new(&text);
        if candidate.is_absolute() {
            return candidate.is_dir();
        }

        let root = match self.system_root.as_deref() {
            Some(root) => root.to_path_buf(),
            None => {
                let Some(prefix) = self.paths.system_path.as_deref() else {
                    return false;
                };
                let Ok(decoded) = self.script_codec.decode(prefix, prefix) else {
                    return false;
                };
                std::path::PathBuf::from(decoded)
            }
        };
        root.join(text.trim_start_matches('/')).is_dir()
    }

    pub(crate) fn file_association(&self, _path: &std::path::Path) -> Option<Vec<u8>> {
        Some(Vec::new())
    }
}

impl Vm {
    pub(crate) fn save_root_path(&self, path: &[u8]) -> Option<std::path::PathBuf> {
        let prefixed = self
            .paths
            .save_path
            .as_deref()
            .is_some_and(|prefix| path.starts_with(prefix));

        let save_prefixed = path.starts_with(b"save/") || path.starts_with(b"save\\");
        let rel: &[u8] = match self.paths.save_path.as_deref() {
            Some(prefix) if path.starts_with(prefix) => &path[prefix.len()..],
            _ => {
                if let Some(rest) = path.strip_prefix(b"save/").or_else(|| path.strip_prefix(b"save\\")) {
                    rest
                } else if !path.is_empty() && !path.contains(&b'/') && !path.contains(&b'\\') {
                    path
                } else {
                    return None;
                }
            }
        };
        if rel.is_empty() {
            return None;
        }
        let text = self.script_codec.decode(rel, rel).ok()?;

        let mut text = text.replace('\\', "/");
        while text.contains("//") {
            text = text.replace("//", "/");
        }
        if prefixed || save_prefixed {
            text = text.trim_start_matches('/').to_string();
        }
        if text.split('/').any(|c| c == "..") {
            return None;
        }

        if text.starts_with('/') || (cfg!(windows) && text.contains(':')) {
            return None;
        }
        let root = match self.save_root.as_deref() {
            Some(root) => root.to_path_buf(),
            None => {
                let prefix = self.paths.save_path.as_deref()?;
                std::path::PathBuf::from(self.script_codec.decode(prefix, prefix).ok()?)
            }
        };
        Some(root.join(text))
    }

    pub(crate) fn save_root_fs_exists(&self, path: &[u8]) -> bool {
        self.save_root_path(path).is_some_and(|p| p.exists())
    }
}
