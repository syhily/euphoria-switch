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
use crate::ypf::YPF_MAGIC;
use crate::ypf::YPF_PROFILE;
use crate::ypf::candidate::find_embedded_ypf;
use crate::ypf::candidate::io_error;
use crate::ypf::candidate::path_bytes;
use crate::ypf::header::ChecksumPolicy;
use crate::ypf::header::YpfHeader;
use crate::ypf::header::YpfParseStats;
use crate::ypf::parse::parse_index;
use crate::ypf::profile::index_len_for;
use crate::ypf::select::select_layout;
use crate::ypf::source::YpfSource;

impl YpfSource {
    pub fn open(path: impl AsRef<Path>, codec: Codec) -> Result<Self, Diag> {
        Self::open_with_policy(path, codec, ChecksumPolicy::Strict)
    }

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

        let version = u32::from_le_bytes([head[4], head[5], head[6], head[7]]);
        let entry_count = u32::from_le_bytes([head[8], head[9], head[10], head[11]]);
        let dir_or_index = u32::from_le_bytes([head[12], head[13], head[14], head[15]]);
        let mut reserved = [0u8; 16];
        reserved.copy_from_slice(&head[0x10..0x20]);

        if entry_count == 0 {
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
                stats: YpfParseStats {
                    declared_entries: 0,
                    parsed_entries: 0,
                    index_start: HEADER_LEN,
                    index_bytes: 0,
                    consumed_bytes: 0,
                    closed: true,
                    name_hash_matches: 0,
                    name_key: YPF_PROFILE.name_key,
                    meta_len: YPF_PROFILE.meta_len(),
                    type_counts: Vec::new(),
                    compressed_entries: 0,
                },
                entries: Vec::new(),
                lookup: HashMap::new(),
                lookup_ci: HashMap::new(),
                tree: DirTree::new(),
                file: Mutex::new(file),
                payload_bytes_read: AtomicUsize::new(0),
                checksum_policy,
                loose_warned: AtomicBool::new(false),
            });
        }

        if entry_count as usize > MAX_ENTRY_COUNT {
            return Err(Diag::fatal(code::vfs::YPF_BAD_HEADER, Boundary::Data)
                .at_data(path_bytes(&path), 8)
                .with_detail(format!("entryCount {entry_count} exceeds engine cap {MAX_ENTRY_COUNT}")));
        }

        let index_len = index_len_for(dir_or_index, file_len).ok_or_else(|| {
            Diag::fatal(code::vfs::YPF_BAD_HEADER, Boundary::Data)
                .at_data(path_bytes(&path), 12)
                .with_detail(format!(
                    "+0x0c={dir_or_index:#x} is not an absolute dataStart within fileLen {file_len:#x}"
                ))
        })?;
        if index_len / (YPF_PROFILE.meta_len() + 5) < entry_count as usize {
            return Err(Diag::fatal(code::vfs::YPF_BAD_HEADER, Boundary::Data)
                .at_data(path_bytes(&path), 12)
                .with_detail(format!("{entry_count} entries cannot fit in {index_len} index bytes")));
        }

        let mut block = vec![0u8; index_len];
        file.seek(SeekFrom::Start(base_offset + HEADER_LEN as u64))
            .map_err(|e| io_error(&path, e))?;
        file.read_exact(&mut block).map_err(|e| {
            Diag::fatal(code::vfs::YPF_BAD_HEADER, Boundary::Data)
                .at_data(path_bytes(&path), HEADER_LEN as u64)
                .with_detail(format!("cannot read index block: {e}"))
        })?;

        let loose = checksum_policy == ChecksumPolicy::Loose;
        let data_start = (HEADER_LEN + index_len) as u32;
        let parsed = parse_index(&block, entry_count, data_start, file_len, loose);
        let selected = select_layout(parsed, entry_count, index_len, codec, &path)?;

        let mut entries = selected.entries;
        let mut lookup = HashMap::new();
        let mut tree = DirTree::new();
        for (idx, info) in entries.iter_mut().enumerate() {
            if info.normalized.is_root() && !info.name.is_empty() {
                info.normalized = LookupKey::new(&info.name, codec)?;
            }
            if lookup.insert(info.normalized.clone(), idx).is_some() {
                return Err(Diag::fatal(code::vfs::YPF_DUPLICATE_NAME, Boundary::Data)
                    .at_data(info.normalized.as_bytes().to_vec(), 0)
                    .with_detail(format!("duplicate normalized entry name (entry {idx})")));
            }
            tree.insert_file(&info.normalized, info.uncompressed_size as u64)?;
        }

        let mut lookup_ci: HashMap<crate::ypf::source::CiBytes, Option<usize>> = HashMap::new();
        for (idx, info) in entries.iter().enumerate() {
            let raw_key = info.normalized.as_bytes().to_ascii_lowercase();
            match lookup_ci.get_mut(crate::ypf::source::CiSlice::of(&raw_key)) {
                Some(slot) => *slot = None,
                None => {
                    lookup_ci.insert(crate::ypf::source::CiBytes(raw_key), Some(idx));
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
                data_start: selected.data_start,
                reserved,
                file_len,
            },
            stats: selected.stats,
            entries,
            lookup,
            lookup_ci,
            tree,
            file: Mutex::new(file),
            payload_bytes_read: AtomicUsize::new(0),
            checksum_policy,
            loose_warned: AtomicBool::new(false),
        })
    }
}
