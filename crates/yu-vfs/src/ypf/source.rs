use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::path::Path;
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
use crate::ypf::candidate::io_error;
use crate::ypf::header::ChecksumPolicy;
use crate::ypf::header::YpfEntryInfo;
use crate::ypf::header::YpfHeader;
use crate::ypf::header::YpfParseStats;
use crate::ypf::payload::wz_unscramble;
use crate::ypf::profile::HashAlg;
use crate::ypf::profile::YpfDialect;
use crate::ypf::profile::YpfProfile;

pub struct YpfSource {
    pub(crate) path: PathBuf,
    pub(crate) codec: Codec,

    pub(crate) base_offset: u64,
    pub(crate) header: YpfHeader,
    pub(crate) dialect: YpfDialect,
    pub(crate) profile: YpfProfile,
    pub(crate) stats: YpfParseStats,
    pub(crate) entries: Vec<YpfEntryInfo>,

    pub(crate) lookup: HashMap<LookupKey, usize>,

    pub(crate) lookup_ci: HashMap<Vec<u8>, Option<usize>>,
    pub(crate) tree: DirTree,
    pub(crate) file: Mutex<File>,
    pub(crate) payload_bytes_read: AtomicUsize,
    pub(crate) warnings: Vec<Diag>,

    pub(crate) checksum_policy: ChecksumPolicy,

    pub(crate) loose_warned: AtomicBool,
}

impl YpfSource {
    pub fn open(path: impl AsRef<Path>, codec: Codec) -> Result<Self, Diag> {
        Self::open_with_policy(path, codec, ChecksumPolicy::Strict)
    }

    pub fn header(&self) -> &YpfHeader {
        &self.header
    }

    pub(crate) fn entry_index(&self, path: &LookupKey) -> Option<usize> {
        self.lookup.get(path).copied().or_else(|| {
            self.lookup_ci
                .get(&path.as_bytes().to_ascii_lowercase())
                .copied()
                .flatten()
        })
    }

    pub fn base_offset(&self) -> u64 {
        self.base_offset
    }

    pub fn dialect(&self) -> YpfDialect {
        self.dialect
    }

    pub fn profile(&self) -> YpfProfile {
        self.profile
    }

    pub fn stats(&self) -> &YpfParseStats {
        &self.stats
    }

    pub fn entries(&self) -> &[YpfEntryInfo] {
        &self.entries
    }

    pub fn warnings(&self) -> &[Diag] {
        &self.warnings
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

    pub fn path(&self) -> &Path {
        &self.path
    }

    pub(crate) fn read_stored(&self, entry: &YpfEntryInfo) -> Result<Vec<u8>, Diag> {
        self.read_stored_part(entry, entry.compressed_size as usize)
    }

    pub(crate) fn read_stored_part(&self, entry: &YpfEntryInfo, len: usize) -> Result<Vec<u8>, Diag> {
        let mut file = self.file.lock().map_err(|_| {
            Diag::fatal(code::vfs::IO, Boundary::Data)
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
        let actual = entry.data_hash_alg.hash(stored);
        if actual == entry.payload_hash {
            return Ok(());
        }

        let xxh = HashAlg::Xxh32.hash(stored);
        if entry.data_hash_alg != HashAlg::Xxh32 && xxh == entry.payload_hash {
            return Ok(());
        }

        if let Some(unscrambled) = wz_unscramble(stored) {
            if entry.data_hash_alg.hash(&unscrambled) == entry.payload_hash {
                return Ok(());
            }
            if entry.data_hash_alg != HashAlg::Xxh32 && HashAlg::Xxh32.hash(&unscrambled) == entry.payload_hash {
                return Ok(());
            }
        }
        let hashes = format!(
            "stored payload {} {actual:#010x} / xxh32 {xxh:#010x} != index {:#010x}",
            entry.data_hash_alg.as_str(),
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
            .with_detail(format!("{hashes}; engine multi-segment fallback is unimplemented")))
    }

    pub fn checksum_policy(&self) -> ChecksumPolicy {
        self.checksum_policy
    }
}
