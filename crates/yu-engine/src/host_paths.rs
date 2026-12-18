use std::path::{Path, PathBuf};

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct HostPathOverrides {
    pub system_path: Option<PathBuf>,

    pub appdata_path: Option<PathBuf>,

    pub personal_path: Option<PathBuf>,

    pub project_path: Option<Vec<u8>>,
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PlatformHome {
    pub home: Option<PathBuf>,

    pub documents: Option<PathBuf>,
}

impl PlatformHome {
    pub fn resolve() -> Self {
        let home = home_dir();
        let documents = home.as_ref().map(|h| h.join(DOCUMENTS_DIR));
        Self { home, documents }
    }

    pub fn explicit(home: impl Into<PathBuf>) -> Self {
        let home = home.into();
        let documents = home.join(DOCUMENTS_DIR);
        Self {
            home: Some(home),
            documents: Some(documents),
        }
    }
}

const DOCUMENTS_DIR: &str = "Documents";

fn home_dir() -> Option<PathBuf> {
    #[cfg(windows)]
    {
        if let Some(value) = non_empty_var("USERPROFILE") {
            return Some(PathBuf::from(value));
        }

        if let (Some(drive), Some(path)) = (non_empty_var("HOMEDRIVE"), non_empty_var("HOMEPATH")) {
            return Some(PathBuf::from(format!("{drive}{path}")));
        }
        None
    }
    #[cfg(not(windows))]
    {
        non_empty_var("HOME").map(PathBuf::from)
    }
}

fn non_empty_var(name: &str) -> Option<String> {
    std::env::var(name)
        .ok()
        .filter(|value| !value.trim().is_empty())
}

fn script_dir(path: &Path) -> Vec<u8> {
    let mut text = path.to_string_lossy().replace('\\', "/");
    if !text.ends_with('/') {
        text.push('/');
    }
    script_text_bytes(&text)
}

fn script_text_bytes(text: &str) -> Vec<u8> {
    use yu_format::Codec;
    if let Ok(bytes) = Codec::Cp932.encode(text, b"host-path") {
        return bytes;
    }
    let mut out = Vec::with_capacity(text.len());
    for ch in text.chars() {
        match Codec::Cp932.encode_char(ch) {
            Some(code) if code <= 0xff => out.push(code as u8),
            Some(code) => {
                out.push((code & 0xff) as u8);
                out.push((code >> 8) as u8);
            }
            None => out.push(b'?'),
        }
    }
    out
}

pub fn resolve_system_root(save_root: &Path, overrides: &HostPathOverrides) -> PathBuf {
    overrides.system_path.clone().unwrap_or_else(|| {
        save_root
            .parent()
            .filter(|p| !p.as_os_str().is_empty())
            .unwrap_or(save_root)
            .to_path_buf()
    })
}

pub fn resolve_host_paths(
    save_root: &Path,
    overrides: &HostPathOverrides,
    platform: &PlatformHome,
) -> yu_rt::vm::HostPaths {
    let system_root = resolve_system_root(save_root, overrides);
    let appdata = overrides
        .appdata_path
        .clone()
        .or_else(|| platform.home.clone());
    let personal = overrides
        .personal_path
        .clone()
        .or_else(|| platform.documents.clone());
    yu_rt::vm::HostPaths {
        system_path: Some(script_dir(&system_root)),
        save_path: Some(script_dir(save_root)),
        appdata_path: appdata.as_deref().map(script_dir),
        personal_path: personal.as_deref().map(script_dir),
        project_path: overrides.project_path.clone(),
    }
}
