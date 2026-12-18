mod project_group;
pub use project_group::Project;

use std::fs::File;
use std::io::Read;
use std::path::{Path, PathBuf};

use yu_vfs::{ChecksumPolicy, Codec, DataSource, DirSource, Mount, YpfSource};

use crate::{Failure, EXIT_MISSING};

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
    path.parent()
        .unwrap_or_else(|| Path::new("."))
        .to_path_buf()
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
    path.extension()
        .is_some_and(|ext| ext.eq_ignore_ascii_case("ypf"))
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
    dir.is_dir()
        && CONTENT_MARKERS
            .iter()
            .any(|marker| dir.join(marker).is_dir())
}

fn open_ypf(path: &Path, checksum_policy: ChecksumPolicy) -> Result<YpfSource, Failure> {
    YpfSource::open_with_policy(path, CODEC, checksum_policy)
        .map_err(|d| Failure::runtime(format!("failed to open {}: {d}", path.display())))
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
