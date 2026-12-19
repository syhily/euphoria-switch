use std::collections::HashMap;
use std::fs::File;
use std::io::Read;
use std::io::Seek;
use std::io::SeekFrom;
use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::AtomicBool;
use std::sync::atomic::AtomicUsize;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_diag::code;
use yu_format::Codec;

use crate::DirTree;
use crate::LookupKey;
use crate::ypf::HEADER_LEN;
use crate::ypf::MAX_ENTRY_COUNT;
use crate::ypf::VERIFIED_MAX_VERSION;
use crate::ypf::YPF_MAGIC;
use crate::ypf::candidate::find_embedded_ypf;
use crate::ypf::candidate::io_error;
use crate::ypf::candidate::path_bytes;
use crate::ypf::header::ChecksumPolicy;
use crate::ypf::header::YpfHeader;
use crate::ypf::header::YpfParseStats;
use crate::ypf::profile::YpfDialect;
use crate::ypf::profile::candidate_profiles;
use crate::ypf::profile::index_len_for;
use crate::ypf::select::IndexRegion;
use crate::ypf::select::select_layout;
use crate::ypf::source::YpfSource;

impl YpfSource {
    pub fn open_with_policy(
        path: impl AsRef<Path>,
        codec: Codec,
        checksum_policy: ChecksumPolicy,
    ) -> Result<Self, Diag> {
        let path = path.as_ref().to_path_buf();
        let mut file = File::open(&path).map_err(|e| io_error(&path, e))?;
        let total_len = file.metadata().map_err(|e| io_error(&path, e))?.len();

        let mut magic = [0u8; 4];
        file.read_exact(&mut magic).map_err(|e| {
            Diag::fatal(code::vfs::YPF_BAD_HEADER, Boundary::Data)
                .at_data(path_bytes(&path), 0)
                .with_detail(format!("cannot read 4-byte magic: {e}"))
        })?;
        let base_offset = if magic == YPF_MAGIC {
            0
        } else if magic[..2] == *b"MZ" {
            find_embedded_ypf(&mut file, total_len, &path)?.ok_or_else(|| {
                Diag::fatal(code::vfs::YPF_BAD_MAGIC, Boundary::Data)
                    .at_data(path_bytes(&path), 0)
                    .with_detail("MZ executable has no YSER/header_size/YPF\\0 embedded pack")
            })?
        } else {
            return Err(Diag::fatal(code::vfs::YPF_BAD_MAGIC, Boundary::Data)
                .at_data(path_bytes(&path), 0)
                .with_detail(format!("expected YPF\\0 or MZ/YSER-embedded pack, found {magic:02x?}")));
        };
        let file_len = total_len - base_offset;

        let mut head = [0u8; HEADER_LEN];
        file.seek(SeekFrom::Start(base_offset))
            .map_err(|e| io_error(&path, e))?;
        file.read_exact(&mut head).map_err(|e| {
            Diag::fatal(code::vfs::YPF_BAD_HEADER, Boundary::Data)
                .at_data(path_bytes(&path), base_offset)
                .with_detail(format!("cannot read {HEADER_LEN}-byte header: {e}"))
        })?;
        if head[..4] != YPF_MAGIC {
            return Err(Diag::fatal(code::vfs::YPF_BAD_MAGIC, Boundary::Data)
                .at_data(path_bytes(&path), base_offset)
                .with_detail(format!("expected YPF\\0, found {:02x?}", &head[..4])));
        }

        let version = u32::from_le_bytes(head[4..8].try_into().unwrap());
        let entry_count = u32::from_le_bytes(head[8..12].try_into().unwrap());

        let dir_or_index = u32::from_le_bytes(head[12..16].try_into().unwrap());
        let reserved: [u8; 16] = head[0x10..0x20].try_into().unwrap();

        let _ = VERIFIED_MAX_VERSION;
        if entry_count == 0 {
            let profile = candidate_profiles()[0];
            return Ok(Self {
                path,
                codec,
                base_offset,
                header: YpfHeader {
                    version,
                    entry_count,
                    data_start: dir_or_index,
                    reserved,
                    file_len,
                },
                dialect: YpfDialect::Empty,
                profile,
                stats: YpfParseStats {
                    declared_entries: 0,
                    parsed_entries: 0,
                    index_start: HEADER_LEN,
                    index_bytes: 0,
                    consumed_bytes: 0,
                    closed: true,
                    name_hash_matches: 0,
                    name_key: 0xff,
                    profile,
                    meta_len: profile.meta_len(),
                    type_counts: Vec::new(),
                    compressed_entries: 0,
                },
                entries: Vec::new(),
                lookup: HashMap::new(),
                lookup_ci: HashMap::new(),
                tree: DirTree::new(),
                file: Mutex::new(file),
                payload_bytes_read: AtomicUsize::new(0),
                warnings: Vec::new(),
                checksum_policy,
                loose_warned: AtomicBool::new(false),
            });
        }

        if entry_count as usize > MAX_ENTRY_COUNT {
            return Err(Diag::fatal(code::vfs::YPF_BAD_HEADER, Boundary::Data)
                .at_data(path_bytes(&path), 8)
                .with_detail(format!("entryCount {entry_count} exceeds engine cap {MAX_ENTRY_COUNT}")));
        }

        let profiles = candidate_profiles();
        let max_index_len = profiles
            .iter()
            .filter_map(|p| index_len_for(p.index_size, dir_or_index, file_len))
            .max()
            .unwrap_or(0);
        if max_index_len == 0 {
            return Err(Diag::fatal(code::vfs::YPF_BAD_HEADER, Boundary::Data)
                .at_data(path_bytes(&path), 12)
                .with_detail(format!(
                    "+0x0c={dir_or_index:#x} fits neither an absolute dataStart nor a \
                     relative index size within fileLen {file_len:#x}"
                )));
        }

        let mut block = vec![0u8; max_index_len];
        file.seek(SeekFrom::Start(base_offset + HEADER_LEN as u64))
            .map_err(|e| io_error(&path, e))?;
        file.read_exact(&mut block).map_err(|e| {
            Diag::fatal(code::vfs::YPF_BAD_HEADER, Boundary::Data)
                .at_data(path_bytes(&path), HEADER_LEN as u64)
                .with_detail(format!("cannot read index block: {e}"))
        })?;

        let loose = checksum_policy == ChecksumPolicy::Loose;
        let region = IndexRegion {
            bytes: &block,
            entry_count,
            dir_or_index,
            file_len,
        };
        let (dialect, profile, data_start, mut entries, stats, warnings) =
            select_layout(region, &profiles, codec, &path, loose)?;

        let mut lookup = HashMap::new();
        let mut tree = DirTree::new();
        for (idx, info) in entries.iter_mut().enumerate() {
            if info.normalized.is_root() && !info.name.is_empty() {
                info.normalized = LookupKey::new(&info.name, codec)?;
            }

            if lookup.insert(info.normalized.clone(), idx).is_some() {
                return Err(Diag::fatal(code::vfs::YPF_DUPLICATE_NAME, Boundary::Data)
                    .at_data(info.normalized.as_bytes().to_vec(), 0)
                    .with_detail(format!(
                        "duplicate normalized entry name (entry {idx});                          engine duplicate-name semantics are not verified"
                    )));
            }
            tree.insert_file(&info.normalized, info.uncompressed_size as u64)?;
        }

        let mut lookup_ci: HashMap<Vec<u8>, Option<usize>> = HashMap::new();
        for (idx, info) in entries.iter().enumerate() {
            let key = info.normalized.as_bytes().to_ascii_lowercase();
            match lookup_ci.get_mut(&key) {
                Some(slot) => *slot = None,
                None => {
                    lookup_ci.insert(key, Some(idx));
                }
            }
        }

        Ok(Self {
            path,
            codec,
            base_offset,
            header: YpfHeader {
                version,
                entry_count,
                data_start,
                reserved,
                file_len,
            },
            dialect,
            profile,
            stats,
            entries,
            lookup,
            lookup_ci,
            tree,
            file: Mutex::new(file),
            payload_bytes_read: AtomicUsize::new(0),
            warnings,
            checksum_policy,
            loose_warned: AtomicBool::new(false),
        })
    }
}
