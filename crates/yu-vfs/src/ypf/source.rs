use std::borrow::Borrow;
use std::collections::HashMap;
use std::fs::File;
use std::hash::Hash;
use std::hash::Hasher;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::path::PathBuf;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;
use std::sync::atomic::Ordering;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;
use yu_format::Codec;

use crate::DirTree;
use crate::LookupKey;
use crate::ypf::YPF_PROFILE;
use crate::ypf::candidate::io_error;
use crate::ypf::header::ChecksumPolicy;
use crate::ypf::header::YpfEntryInfo;
use crate::ypf::header::YpfHeader;
use crate::ypf::header::YpfParseStats;

pub struct YpfSource {
    pub(crate) path: PathBuf,
    pub(crate) codec: Codec,
    pub(crate) base_offset: u64,
    pub(crate) header: YpfHeader,
    pub(crate) stats: YpfParseStats,
    pub(crate) entries: Vec<YpfEntryInfo>,
    pub(crate) lookup: HashMap<LookupKey, usize>,
    pub(crate) lookup_ci: HashMap<CiBytes, Option<usize>>,
    pub(crate) tree: DirTree,
    pub(crate) file: Mutex<File>,
    pub(crate) payload_bytes_read: AtomicUsize,
    pub(crate) checksum_policy: ChecksumPolicy,
    pub(crate) loose_warned: AtomicBool,
}

impl std::fmt::Debug for YpfSource {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("YpfSource")
            .field("path", &self.path)
            .field("codec", &self.codec)
            .field("base_offset", &self.base_offset)
            .field("header", &self.header)
            .field("stats", &self.stats)
            .field("entries", &self.entries.len())
            .finish()
    }
}

impl YpfSource {
    pub fn header(&self) -> &YpfHeader {
        &self.header
    }

    pub(crate) fn entry_index(&self, path: &LookupKey) -> Option<usize> {
        self.lookup
            .get(path)
            .copied()
            .or_else(|| self.lookup_ci.get(CiSlice::of(path.as_bytes())).copied().flatten())
    }

    pub fn base_offset(&self) -> u64 {
        self.base_offset
    }

    pub fn stats(&self) -> &YpfParseStats {
        &self.stats
    }

    pub fn entries(&self) -> &[YpfEntryInfo] {
        &self.entries
    }

    pub fn codec(&self) -> Codec {
        self.codec
    }

    pub fn payload_bytes_read(&self) -> usize {
        self.payload_bytes_read.load(Ordering::Relaxed)
    }

    pub fn reset_payload_bytes_read(&self) {
        self.payload_bytes_read.store(0, Ordering::Relaxed);
    }

    pub(crate) fn source_name(&self) -> &str {
        "ypf"
    }

    pub(crate) fn read_stored(&self, entry: &YpfEntryInfo) -> Result<Vec<u8>, Diag> {
        self.read_stored_part(entry, entry.compressed_size as usize)
    }

    pub(crate) fn read_stored_part(&self, entry: &YpfEntryInfo, len: usize) -> Result<Vec<u8>, Diag> {
        let mut file = self.file.lock().map_err(|_| {
            Diag::fatal(code::vfs::YPF_BAD_ENTRY, Boundary::Data)
                .at_data(entry.name.clone(), entry.data_offset)
                .with_detail("ypf file mutex poisoned")
        })?;
        file.seek(SeekFrom::Start(self.base_offset + entry.data_offset))
            .map_err(|e| io_error(&self.path, e))?;
        let mut raw = vec![0u8; len];
        file.read_exact(&mut raw).map_err(|e| {
            Diag::fatal(code::vfs::YPF_BAD_ENTRY, Boundary::Data)
                .at_data(entry.name.clone(), entry.data_offset)
                .with_detail(format!(
                    "payload read failed ({len} bytes at {:#x}): {e}",
                    entry.data_offset
                ))
        })?;
        self.payload_bytes_read.fetch_add(len, Ordering::Relaxed);
        Ok(raw)
    }

    pub(crate) fn verify_payload_hash(&self, entry: &YpfEntryInfo, stored: &[u8]) -> Result<(), Diag> {
        let actual = YPF_PROFILE.data_hash.hash(stored);
        if actual == entry.payload_hash {
            return Ok(());
        }
        let hashes = format!(
            "stored payload adler32 {actual:#010x} != index {:#010x}",
            entry.payload_hash
        );
        if self.checksum_policy == ChecksumPolicy::Loose {
            let name = String::from_utf8_lossy(&entry.name);
            if !self.loose_warned.swap(true, Ordering::Relaxed) {
                log::warn!(
                    target: "yu-vfs",
                    "{}: {} (entry `{}` at {:#x}); compat-mode=loose: accepting patched payload \
                     (further mismatches log at debug)",
                    self.path.display(),
                    hashes,
                    name,
                    entry.data_offset
                );
            } else {
                log::debug!(
                    target: "yu-vfs",
                    "{}: {} (entry `{}` at {:#x}); compat-mode=loose: accepting",
                    self.path.display(),
                    hashes,
                    name,
                    entry.data_offset
                );
            }
            return Ok(());
        }
        Err(Diag::unimplemented(code::vfs::YPF_CHECKSUM, Boundary::Data)
            .at_data(entry.name.clone(), entry.data_offset)
            .with_detail(hashes))
    }

    pub fn checksum_policy(&self) -> ChecksumPolicy {
        self.checksum_policy
    }
}

pub(crate) struct CiBytes(pub(crate) Vec<u8>);

impl Hash for CiBytes {
    fn hash<H: Hasher>(&self, state: &mut H) {
        Hash::hash(&self.0, state);
    }
}

impl PartialEq for CiBytes {
    fn eq(&self, other: &Self) -> bool {
        self.0 == other.0
    }
}

impl Eq for CiBytes {}

impl Borrow<CiSlice> for CiBytes {
    fn borrow(&self) -> &CiSlice {
        CiSlice::of(&self.0)
    }
}

#[repr(transparent)]
pub(crate) struct CiSlice([u8]);

impl CiSlice {
    pub(crate) fn of(bytes: &[u8]) -> &Self {
        // SAFETY: CiSlice is a transparent wrapper over [u8] with identical layout.
        unsafe { std::mem::transmute::<&[u8], &Self>(bytes) }
    }
}

impl Hash for CiSlice {
    fn hash<H: Hasher>(&self, state: &mut H) {
        for &b in &self.0 {
            b.to_ascii_lowercase().hash(state);
        }
    }
}

impl PartialEq for CiSlice {
    fn eq(&self, other: &Self) -> bool {
        self.0.eq_ignore_ascii_case(&other.0)
    }
}

impl Eq for CiSlice {}
