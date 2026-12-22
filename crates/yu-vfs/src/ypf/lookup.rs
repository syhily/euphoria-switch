use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::sync::atomic::Ordering;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;

use crate::DataSource;
use crate::Entry;
use crate::LookupKey;
use crate::missing;
use crate::ypf::candidate::io_error;
use crate::ypf::payload::decompress_payload;
use crate::ypf::source::YpfSource;
use crate::ypf::zlib_prefix;

impl DataSource for YpfSource {
    fn open_prefix(&self, path: &LookupKey, max: usize) -> Result<Vec<u8>, Diag> {
        let Some(idx) = self.entry_index(path) else {
            return Err(missing(path, self.source_name()));
        };
        let entry = &self.entries[idx];
        let want = max.min(entry.uncompressed_size as usize);
        if want == 0 {
            return Ok(Vec::new());
        }
        if want == entry.uncompressed_size as usize {
            return self.open(path);
        }
        if entry.compressed {
            let comp_len = entry.compressed_size as usize;
            let chunk_len = comp_len.min(want.saturating_mul(2).max(4096));
            if chunk_len < comp_len {
                let compressed = self.read_stored_part(entry, chunk_len)?;
                if let Some(out) = zlib_prefix(&compressed, want) {
                    return Ok(out);
                }
            }
            let mut bytes = self.open(path)?;
            bytes.truncate(max);
            return Ok(bytes);
        }
        if entry.compressed_size != entry.uncompressed_size {
            return Err(Diag::fatal(code::vfs::YPF_BAD_ENTRY, Boundary::Data)
                .at_data(path.as_bytes().to_vec(), entry.data_offset)
                .with_detail(format!(
                    "stored entry has compressedSize {} != uncompressedSize {}",
                    entry.compressed_size, entry.uncompressed_size
                )));
        }
        self.read_stored_part(entry, want)
    }

    fn open_range(&self, path: &LookupKey, offset: u64, len: usize) -> Result<Vec<u8>, Diag> {
        let Some(idx) = self.entry_index(path) else {
            return Err(missing(path, self.source_name()));
        };
        let entry = &self.entries[idx];
        if entry.compressed {
            let bytes = self.open(path)?;
            let start = usize::try_from(offset).unwrap_or(bytes.len()).min(bytes.len());
            let end = start.saturating_add(len).min(bytes.len());
            return Ok(bytes[start..end].to_vec());
        }
        if entry.compressed_size != entry.uncompressed_size {
            return Err(Diag::fatal(code::vfs::YPF_BAD_ENTRY, Boundary::Data)
                .at_data(path.as_bytes().to_vec(), entry.data_offset)
                .with_detail(format!(
                    "stored entry has compressedSize {} != uncompressedSize {}",
                    entry.compressed_size, entry.uncompressed_size
                )));
        }
        let total = u64::from(entry.uncompressed_size);
        if offset >= total || len == 0 {
            return Ok(Vec::new());
        }
        let want = (total - offset).min(len as u64) as usize;
        let mut file = self.file.lock().map_err(|_| {
            Diag::fatal(code::vfs::IO, Boundary::Data)
                .at_data(entry.name.clone(), entry.data_offset)
                .with_detail("ypf file mutex poisoned")
        })?;
        file.seek(SeekFrom::Start(self.base_offset + entry.data_offset + offset))
            .map_err(|e| io_error(&self.path, e))?;
        let mut raw = vec![0u8; want];
        file.read_exact(&mut raw).map_err(|e| {
            Diag::fatal(code::vfs::YPF_BAD_ENTRY, Boundary::Data)
                .at_data(entry.name.clone(), entry.data_offset + offset)
                .with_detail(format!("payload range read failed ({want} bytes at +{offset:#x}): {e}"))
        })?;
        self.payload_bytes_read.fetch_add(want, Ordering::Relaxed);
        Ok(raw)
    }

    fn file_len(&self, path: &LookupKey) -> Option<u64> {
        let entry = self.entries.get(self.entry_index(path)?)?;
        (!entry.compressed).then_some(u64::from(entry.uncompressed_size))
    }

    fn open(&self, path: &LookupKey) -> Result<Vec<u8>, Diag> {
        let Some(idx) = self.entry_index(path) else {
            return Err(missing(path, self.source_name()));
        };
        let entry = &self.entries[idx];
        let raw = self.read_stored(entry)?;
        self.verify_payload_hash(entry, &raw)?;

        if entry.compressed {
            decompress_payload(&raw, entry.uncompressed_size, path.as_bytes(), entry.data_offset)
        } else {
            if entry.compressed_size != entry.uncompressed_size {
                return Err(Diag::fatal(code::vfs::YPF_BAD_ENTRY, Boundary::Data)
                    .at_data(path.as_bytes().to_vec(), entry.data_offset)
                    .with_detail(format!(
                        "stored entry has compressedSize {} != uncompressedSize {}",
                        entry.compressed_size, entry.uncompressed_size
                    )));
            }
            Ok(raw)
        }
    }

    fn exists(&self, path: &LookupKey) -> bool {
        self.entry_index(path).is_some()
    }

    fn list(&self, path: &LookupKey) -> Result<Vec<Entry>, Diag> {
        self.tree.list(path, self.source_name())
    }

    fn source_name(&self) -> &str {
        "ypf"
    }
}
