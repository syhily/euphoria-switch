#![allow(clippy::result_large_err)]

pub mod dir;
pub mod disk;
pub mod encoding;
pub mod key;
pub mod mem;
pub mod mount;
pub mod tree;
pub mod ypf;

pub use dir::DirSource;
pub use encoding::Decision as EncodingDecision;
pub use encoding::TextEncoding;
pub use encoding::detect as detect_encoding;
pub use key::LookupKey;
pub use key::normalize_component;
pub use key::split_components;
pub use mem::MemSource;
pub use mem::SharedMem;
pub use mount::Mount;
pub use tree::DirTree;
pub use tree::Entry;
pub use tree::EntryKind;
pub use ypf::ChecksumPolicy;
pub use ypf::YpfDialect;
pub use ypf::YpfEntryInfo;
pub use ypf::YpfHeader;
pub use ypf::YpfParseStats;
pub use ypf::YpfSource;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;
pub use yu_format::Codec;

pub trait DataSource: Send + Sync {
    fn open(&self, path: &LookupKey) -> Result<Vec<u8>, Diag>;

    fn open_prefix(&self, path: &LookupKey, max: usize) -> Result<Vec<u8>, Diag> {
        let mut bytes = self.open(path)?;
        bytes.truncate(max);
        Ok(bytes)
    }

    fn open_range(&self, path: &LookupKey, offset: u64, len: usize) -> Result<Vec<u8>, Diag> {
        let bytes = self.open(path)?;
        let start = usize::try_from(offset).unwrap_or(bytes.len()).min(bytes.len());
        let end = start.saturating_add(len).min(bytes.len());
        Ok(bytes[start..end].to_vec())
    }

    fn file_len(&self, _path: &LookupKey) -> Option<u64> {
        None
    }

    fn exists(&self, path: &LookupKey) -> bool;

    fn list(&self, path: &LookupKey) -> Result<Vec<Entry>, Diag>;

    fn source_name(&self) -> &str;
}

pub fn missing(path: &LookupKey, source: &str) -> Diag {
    Diag::recoverable(code::vfs::MISSING, Boundary::Data)
        .at_data(path.as_bytes().to_vec(), 0)
        .with_detail(format!("{source}: entry not found"))
}

pub fn not_dir(path: &LookupKey, source: &str) -> Diag {
    Diag::recoverable(code::vfs::NOT_DIR, Boundary::Data)
        .at_data(path.as_bytes().to_vec(), 0)
        .with_detail(format!("{source}: path is a file"))
}

pub(crate) fn collision(path: &LookupKey, source: &str, detail: impl Into<String>) -> Diag {
    Diag::fatal(code::vfs::PATH_COLLISION, Boundary::Data)
        .at_data(path.as_bytes().to_vec(), 0)
        .with_detail(format!("{source}: {}", detail.into()))
}
