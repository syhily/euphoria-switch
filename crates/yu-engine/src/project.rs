mod assemble;
pub mod scenario_walk;
mod sources;

use std::fs::File;
use std::io::Read;
use std::path::Path;
use std::path::PathBuf;

use yu_format::Codec;
use yu_vfs::ChecksumPolicy;
use yu_vfs::YpfSource;

use crate::Failure;

#[derive(Clone)]
pub struct Project {
    pub(crate) root: PathBuf,
    pub(crate) aux_root: PathBuf,
    pub(crate) data_root: PathBuf,
    pub(crate) packs: PackSet,
    pub(crate) loose: Option<PathBuf>,
    pub(crate) resources: Option<PathBuf>,
    pub(crate) patch_root: Option<PathBuf>,
    pub(crate) source_order: SourceOrder,
    pub(crate) checksum_policy: ChecksumPolicy,
    pub(crate) overlay: yu_vfs::SharedMem,
    pub(crate) extra_overlay: Option<std::sync::Arc<dyn ProjectOverlaySource>>,
    pub(crate) pack_cache: std::sync::Arc<std::sync::Mutex<Option<PackCacheEntry>>>,
}

pub trait ProjectOverlaySource: yu_vfs::DataSource + Send + Sync {
    fn label(&self) -> &str;
}

pub(crate) struct PackCacheEntry {
    pub(crate) key: (Vec<PathBuf>, Vec<PathBuf>, yu_vfs::ChecksumPolicy),
    pub(crate) sources: Vec<std::sync::Arc<dyn yu_vfs::DataSource>>,
}

impl std::fmt::Debug for Project {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("Project")
            .field("root", &self.root)
            .field("data_root", &self.data_root)
            .field("packs", &self.packs)
            .field("patch_root", &self.patch_root)
            .finish_non_exhaustive()
    }
}

impl Project {
    pub fn checksum_policy(&self) -> ChecksumPolicy {
        self.checksum_policy
    }

    pub fn set_checksum_policy(&mut self, policy: ChecksumPolicy) {
        self.checksum_policy = policy;
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    #[must_use]
    pub fn ysc_version(&self) -> Option<u32> {
        let source = self.open_source().ok()?;
        let key = yu_vfs::LookupKey::new(b"ysbin/ysc.ybn", CODEC).ok()?;
        let bytes = source.open(&key).ok()?;
        if bytes.len() < 8 || &bytes[..4] != b"YSCM" {
            return None;
        }
        Some(u32::from_le_bytes([bytes[4], bytes[5], bytes[6], bytes[7]]))
    }

    pub fn aux_root(&self) -> &Path {
        &self.aux_root
    }

    pub fn data_root(&self) -> &Path {
        &self.data_root
    }

    pub fn packs(&self) -> &PackSet {
        &self.packs
    }

    pub fn loose(&self) -> Option<&Path> {
        self.loose.as_deref()
    }

    pub fn resources(&self) -> Option<&Path> {
        self.resources.as_deref()
    }

    pub fn patch_root(&self) -> Option<&Path> {
        self.patch_root.as_deref()
    }

    pub fn set_patch_root(&mut self, root: Option<PathBuf>) {
        self.patch_root = root;
    }

    pub fn set_loose_dir(&mut self, dir: Option<PathBuf>) {
        self.loose = dir;
    }

    pub fn set_extra_overlay_source(&mut self, source: Option<std::sync::Arc<dyn ProjectOverlaySource>>) {
        self.extra_overlay = source;
    }

    pub fn set_aux_root(&mut self, root: std::path::PathBuf) {
        self.aux_root = root;
    }

    pub fn entry(&self) -> DataEntry {
        if self.packs.is_empty() {
            DataEntry::Loose(self.loose.clone().unwrap_or_else(|| self.data_root.clone()))
        } else {
            DataEntry::Packed(self.packs.clone())
        }
    }
}

pub const CODEC: Codec = Codec::Cp932;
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

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct PackSet {
    pub base: Vec<PathBuf>,
    pub updates: Vec<PathBuf>,
    pub skipped: Vec<PathBuf>,
}

impl PackSet {
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.base.is_empty() && self.updates.is_empty()
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum DataEntry {
    Packed(PackSet),
    Loose(PathBuf),
}

impl DataEntry {
    #[must_use]
    pub fn kind(&self) -> &'static str {
        match self {
            DataEntry::Packed(_) => "packed",
            DataEntry::Loose(_) => "loose",
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        match self {
            DataEntry::Packed(packs) => packs
                .base
                .first()
                .or_else(|| packs.updates.first())
                .map_or_else(|| Path::new(""), PathBuf::as_path),
            DataEntry::Loose(dir) => dir,
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum SourceOrder {
    #[default]
    LooseFirst,
    PackFirst,
}

impl SourceOrder {
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            SourceOrder::LooseFirst => "loose-first",
            SourceOrder::PackFirst => "pack-first",
        }
    }
}

#[derive(Clone, Debug)]
pub struct DatasetInfo {
    pub kind: &'static str,
    pub path: PathBuf,
    pub bytes: u64,
    pub packs: usize,
    pub updates: usize,
    pub skipped: usize,
}

impl DatasetInfo {
    pub fn summary(&self) -> String {
        format!(
            "{}:{} ({} bytes, packs={} updates={} skipped={})",
            self.kind,
            self.path.display(),
            self.bytes,
            self.packs,
            self.updates,
            self.skipped
        )
    }

    pub fn to_json(&self) -> String {
        format!(
            "{{\"kind\":\"{}\",\"path\":\"{}\",\"bytes\":{},\"packs\":{},\"updates\":{},\"skipped\":{}}}",
            self.kind,
            json_escape(&self.path.to_string_lossy()),
            self.bytes,
            self.packs,
            self.updates,
            self.skipped
        )
    }
}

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

fn update_number(path: &Path) -> Option<u32> {
    let name = path.file_name()?.to_str()?.to_ascii_lowercase();
    let digits = name.strip_prefix("update")?.strip_suffix(".ypf")?;
    if digits.len() != 1 {
        return None;
    }
    let n = digits.parse::<u32>().ok()?;
    (1..=9).contains(&n).then_some(n)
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

fn open_ypf(path: &Path, checksum_policy: ChecksumPolicy) -> Result<YpfSource, Failure> {
    let started = std::time::Instant::now();
    let source = YpfSource::open_with_policy(path, CODEC, checksum_policy)
        .map_err(|d| Failure::runtime(format!("failed to open {}: {d}", path.display())))?;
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
