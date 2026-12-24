mod assemble;
mod sources;

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;

use yu_vfs::YpfSource;

use crate::Failure;

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackSet {
    pub base: Vec<PathBuf>,
    pub skipped: Vec<PathBuf>,
}

impl PackSet {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.base.is_empty()
    }
}

#[derive(Clone)]
pub struct Project {
    pub(crate) root: PathBuf,
    pub(crate) aux_root: PathBuf,
    pub(crate) packs: PackSet,
    pub(crate) loose: Option<PathBuf>,
    pub(crate) resources: Option<PathBuf>,
    pub(crate) overlay: yu_vfs::SharedMem,
    pub(crate) pack_cache: std::sync::Arc<std::sync::Mutex<Option<PackCacheEntry>>>,
    pub(crate) dir_cache: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<ProjectDirSources>>>>,
    pub(crate) mount_cache: std::sync::Arc<std::sync::Mutex<Option<std::sync::Arc<yu_vfs::Mount>>>>,
}

pub(crate) struct ProjectDirSources {
    pub(crate) loose: Option<std::sync::Arc<yu_vfs::DirSource>>,
    pub(crate) resources: Option<std::sync::Arc<yu_vfs::DirSource>>,
    pub(crate) aux: Option<std::sync::Arc<yu_vfs::DirSource>>,
}

pub(crate) struct PackCacheEntry {
    pub(crate) key: Vec<PathBuf>,
    pub(crate) sources: Vec<std::sync::Arc<dyn yu_vfs::DataSource>>,
}

impl std::fmt::Debug for Project {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Project")
            .field("root", &self.root)
            .field("packs", &self.packs)
            .finish_non_exhaustive()
    }
}

impl Project {
    pub fn root(&self) -> &Path {
        &self.root
    }

    pub(crate) fn aux_root(&self) -> &Path {
        &self.aux_root
    }
}

const YPF_MAGIC: [u8; 4] = *b"YPF\0";
const CONTENT_MARKERS: &[&str] = &[
    "ysbin",
    "cg",
    "cgsys",
    "se",
    "bgm",
    "voice",
    "voicefast",
    "config",
    "save",
    "pac",
];

fn parent_dir(path: &Path) -> PathBuf {
    path.parent().unwrap_or_else(|| Path::new(".")).to_path_buf()
}

fn scan_dirs(roots: &[&Path]) -> Vec<PathBuf> {
    let mut dirs: Vec<PathBuf> = Vec::with_capacity(roots.len() * 2);
    for base in roots {
        for candidate in [base.to_path_buf(), base.join("pac")] {
            if !dirs.iter().any(|d| d == &candidate) {
                dirs.push(candidate);
            }
        }
    }
    dirs
}

fn is_ypf_name(path: &Path) -> bool {
    path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("ypf"))
}

fn has_ypf_magic(path: &Path) -> bool {
    let Ok(mut file) = File::open(path) else {
        return false;
    };
    let mut magic = [0u8; 4];
    file.read_exact(&mut magic).is_ok() && magic == YPF_MAGIC
}

fn looks_like_data_root(dir: &Path) -> bool {
    dir.is_dir() && CONTENT_MARKERS.iter().any(|marker| dir.join(marker).is_dir())
}

fn open_ypf(path: &Path) -> Result<YpfSource, Failure> {
    let started = std::time::Instant::now();
    let source =
        YpfSource::open(path).map_err(|d| Failure::runtime(format!("failed to open {}: {d}", path.display())))?;
    log::info!(
        target: "yu-cli::engine",
        "startup: open ypf {} took {:.1}ms",
        path.file_name().map_or_else(|| path.display().to_string(), |n| n.to_string_lossy().into_owned()),
        started.elapsed().as_secs_f64() * 1000.0
    );
    Ok(source)
}

pub fn json_escape(value: &str) -> String {
    let mut out = String::with_capacity(value.len());
    for ch in value.chars() {
        match ch {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => out.push_str(&format!("\\u{:04x}", c as u32)),
            c => out.push(c),
        }
    }
    out
}
