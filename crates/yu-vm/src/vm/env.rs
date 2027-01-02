use crate::vm::HostPaths;

pub struct Env {
    pub(crate) sys_count: u16,

    pub(crate) argv: Vec<Vec<u8>>,

    pub(crate) paths: HostPaths,

    pub(crate) save_root: Option<std::path::PathBuf>,

    pub(crate) system_root: Option<std::path::PathBuf>,

    pub(crate) window_init_pos: i64,

    pub(crate) save_path_type: i64,

    pub(crate) disk_free_bytes: Option<u64>,
}

impl Env {
    pub fn argv(&self) -> &[Vec<u8>] {
        &self.argv
    }
    pub(crate) fn host_paths(&self) -> &HostPaths {
        &self.paths
    }
    pub(crate) fn window_init_pos(&self) -> i64 {
        self.window_init_pos
    }
    pub fn save_path_type(&self) -> i64 {
        self.save_path_type
    }
    pub fn disk_free_bytes(&self) -> Option<u64> {
        self.disk_free_bytes
    }
    pub(crate) fn disk_dir_exists(&self, path: &[u8]) -> bool {
        let decoded =
            yu_format::codec::decode(path, path).unwrap_or_else(|_| String::from_utf8_lossy(path).into_owned());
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
                let Ok(decoded) = yu_format::codec::decode(prefix, prefix) else {
                    return false;
                };
                std::path::PathBuf::from(decoded)
            }
        };
        root.join(text.trim_start_matches('/')).is_dir()
    }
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
        let text = yu_format::codec::decode(rel, rel).ok()?;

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
                std::path::PathBuf::from(yu_format::codec::decode(prefix, prefix).ok()?)
            }
        };
        Some(root.join(text))
    }
}
