use std::path::PathBuf;
use yu_diag::code;
use yu_vfs::ypf::*;
use yu_vfs::{Codec, DataSource, LookupKey};

const MODERN: YpfProfile = YpfProfile {
    index_size: IndexSizeMode::AbsoluteDataStart,
    entry_width: EntryWidth::Meta22,
    name_hash: HashAlg::Murmur2,
    data_hash: HashAlg::Murmur2,
    name_key: 0xff,
    len_map: LenMap::V000,
};
const LEGACY_CRC: YpfProfile = YpfProfile {
    index_size: IndexSizeMode::AbsoluteDataStart,
    entry_width: EntryWidth::Meta18,
    name_hash: HashAlg::Crc32,
    data_hash: HashAlg::Adler32,
    name_key: 0xff,
    len_map: LenMap::V000,
};

#[test]
fn name_len_table_is_an_involution() {
    for i in 0..256u16 {
        let b = i as u8;
        let mapped = NAME_LEN_TABLE_00[b as usize];
        assert_eq!(NAME_LEN_TABLE_00[mapped as usize], b);
    }
    assert_eq!(NAME_LEN_TABLE_00[0x12], 0x12);
    assert_eq!(NAME_LEN_TABLE_00[3], 0x48);
    assert_eq!(NAME_LEN_TABLE_00[0x48], 3);
}

#[test]
fn known_len_encodes_roundtrip() {
    for len in 0u16..=255 {
        let len = len as u8;
        let len_enc = name_len_code(len, 495);
        assert_eq!(name_len_from_code(len_enc, 495), len);
    }
}

#[test]
fn candidate_profiles_cover_known_families_without_version() {
    let profiles = candidate_profiles();
    assert!(profiles.contains(&MODERN));
    assert!(profiles.contains(&LEGACY_CRC));
    assert!(profiles.iter().any(|p| p.name_hash == HashAlg::Adler32));
    for map in [LenMap::V000, LenMap::V004, LenMap::V010, LenMap::V500] {
        assert!(profiles.iter().any(|p| p.len_map == map), "{map:?}");
    }
    assert!(profiles
        .iter()
        .any(|p| p.index_size == IndexSizeMode::RelativeSize));
}

#[test]
fn crc32_matches_v473_pack_values() {
    assert_eq!(crc32(br"bg\dot_sq_4.png"), 0x0077_293d);
    assert_eq!(crc32(br"bg\wipeopen\openwipe23.png"), 0x0226_476e);
    assert_eq!(crc32(br"bg\ef1\bg_kaisou_wh_waku.png"), 0x00ae_2b24);
}

#[test]
fn adler32_matches_reference_values() {
    assert_eq!(adler32(b""), 1);
    assert_eq!(adler32(b"Wikipedia"), 0x11e6_0398);
}

#[test]
fn murmur2_matches_official_pack_values() {
    assert_eq!(murmur2(br"ysbin\yst00034.ybn", 0), 0x0033_ae52);

    assert_eq!(murmur2(b"", 0), 0);
    assert_eq!(murmur2(b"hello", 0), 0xe561_29cb);
}

#[test]
fn murmur2_xor_matches_bytewise_for_all_keys() {
    let xor = |data: &[u8], key: u8| -> Vec<u8> { data.iter().map(|b| b ^ key).collect() };

    let samples: [&[u8]; 6] = [b"", b"a", b"ab", b"abc", b"abcd", br"ysbin\yst00034.ybn"];
    let long: Vec<u8> = (0..257u32).map(|i| (i * 37 + 11) as u8).collect();
    for key in 0u16..=255 {
        let key = key as u8;
        for data in samples {
            assert_eq!(
                murmur2_xor(data, key, 0),
                murmur2(&xor(data, key), 0),
                "key {key:#04x} len {}",
                data.len()
            );
        }
        assert_eq!(
            murmur2_xor(&long, key, 0),
            murmur2(&xor(&long, key), 0),
            "long key {key:#04x}"
        );

        assert_eq!(
            murmur2_xor(&long, key, 0x1234_5678),
            murmur2(&xor(&long, key), 0x1234_5678),
            "seeded long key {key:#04x}"
        );
    }
}

#[test]
fn verified_dialect_requires_engine_layout() {
    assert!(YpfDialect::HashedLen {
        index_start: 0x20,
        name_key: 0xff
    }
    .is_verified());
    assert!(!YpfDialect::HashedLen {
        index_start: 0x24,
        name_key: 0xff
    }
    .is_verified());
    assert!(!YpfDialect::HashedLen {
        index_start: 0x20,
        name_key: 0xc9
    }
    .is_verified());
}

#[test]
fn data_offset_is_read_as_u64() {
    let name = b"a.bin";
    let mut block = Vec::new();
    block.extend_from_slice(&murmur2(name, 0).to_le_bytes());
    block.push(name_len_code(name.len() as u8, 495));
    block.extend(name.iter().map(|b| !*b));
    block.push(0);

    block.push(0);

    block.extend_from_slice(&3u32.to_le_bytes());

    block.extend_from_slice(&3u32.to_le_bytes());

    block.extend_from_slice(&0u32.to_le_bytes());

    block.extend_from_slice(&1u32.to_le_bytes());

    block.extend_from_slice(&murmur2(b"abc", 0).to_le_bytes());

    let candidate = parse_index(&block, 1, 0x20, u32::MAX as u64, MODERN, false);
    assert_eq!(candidate.entries[0].data_offset, 1u64 << 32);
    assert_eq!(candidate.entries[0].unknown0, 1);
    assert!(
        candidate.reject.is_some(),
        "a 1<<32 offset must be out of bounds in a small file"
    );
}

#[test]
fn legacy_meta18_crc32_layout_parses() {
    let name = br"bg\dot_sq_4.png";
    let payload = b"abc";
    let mut block = Vec::new();
    block.extend_from_slice(&crc32(name).to_le_bytes());
    block.push(name_len_code(name.len() as u8, 473));
    block.extend(name.iter().map(|b| !*b));
    block.push(2);

    block.push(0);

    block.extend_from_slice(&(payload.len() as u32).to_le_bytes());

    block.extend_from_slice(&(payload.len() as u32).to_le_bytes());

    block.extend_from_slice(&0x20u32.to_le_bytes());

    block.extend_from_slice(&adler32(payload).to_le_bytes());

    let candidate = parse_index(&block, 1, 0x20, 0x100, LEGACY_CRC, false);
    assert_eq!(candidate.entries.len(), 1);
    assert_eq!(candidate.entries[0].name, name);
    assert_eq!(candidate.entries[0].data_offset, 0x20);
    assert_eq!(candidate.entries[0].unknown0, 0);
    assert_eq!(candidate.entries[0].payload_hash, adler32(payload));
    assert_eq!(candidate.name_key, 0xff);
    assert!(candidate.name_hash_matches == 1);
    assert!(
        candidate.full(),
        "18-byte profile must close and hash-match"
    );
}

#[test]
fn legacy_repack_tail_is_ignored_end_to_end() {
    use std::fs;

    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp")
        });
    let dir = base.join(format!("yu-vfs-legacy-tail-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("legacy-tail.ypf");

    let entries = [
        (
            br"bg\dot_sq_4.png".as_slice(),
            b"\x89PNG\r\n\x1a\nlegacy".as_slice(),
        ),
        (br"bg\dot_sq_5.png".as_slice(), b"second".as_slice()),
    ];
    let mut index = Vec::new();
    for (name, payload) in entries {
        index.extend_from_slice(&crc32(name).to_le_bytes());
        index.push(name_len_code(name.len() as u8, 473));
        index.extend(name.iter().map(|b| !*b));
        index.push(2); // png
        index.push(0); // stored
        index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
        index.extend_from_slice(&0u32.to_le_bytes()); // offset 占位
        index.extend_from_slice(&adler32(payload).to_le_bytes());
    }
    let tail: Vec<u8> = (0..8u8).map(|i| 0xa0 | i).collect();
    let data_start = (HEADER_LEN + index.len() + tail.len()) as u32;
    let mut off = data_start;
    let mut cursor = 0usize;
    for (name, payload) in entries {
        let meta = 4 + 1 + name.len();
        index[cursor + meta + 10..cursor + meta + 14].copy_from_slice(&off.to_le_bytes());
        cursor += meta + LEGACY_ENTRY_META_LEN;
        off += payload.len() as u32;
    }

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"YPF\0");
    bytes.extend_from_slice(&473u32.to_le_bytes());
    bytes.extend_from_slice(&(entries.len() as u32).to_le_bytes());
    bytes.extend_from_slice(&data_start.to_le_bytes());
    bytes.extend_from_slice(&[0u8; 16]);
    bytes.extend_from_slice(&index);
    bytes.extend_from_slice(&tail);
    for (_, payload) in entries {
        bytes.extend_from_slice(payload);
    }
    fs::write(&path, &bytes).unwrap();

    let source = YpfSource::open(&path, Codec::Cp932).unwrap();
    assert_eq!(source.profile().entry_width, EntryWidth::Meta18);
    assert_eq!(source.stats().parsed_entries, 2);
    assert_eq!(source.entries().len(), 2);
    assert!(
        source.stats().closed,
        "4×entryCount legacy tail must count as closed"
    );
    assert_eq!(source.stats().consumed_bytes, index.len());
    assert_eq!(source.stats().index_bytes, index.len() + tail.len());
    for (name, payload) in entries {
        let key = LookupKey::new(name, Codec::Cp932).unwrap();
        assert_eq!(source.open(&key).unwrap(), payload);
    }

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn legacy_tail_with_wrong_length_still_rejected() {
    let name = b"a.bin";
    let mut block = Vec::new();
    block.extend_from_slice(&crc32(name).to_le_bytes());
    block.push(name_len_code(name.len() as u8, 473));
    block.extend(name.iter().map(|b| !*b));
    block.push(2); // png
    block.push(0); // stored
    block.extend_from_slice(&0u32.to_le_bytes()); // usize
    block.extend_from_slice(&0u32.to_le_bytes()); // csize
    block.extend_from_slice(&0u32.to_le_bytes()); // offset
    block.extend_from_slice(&adler32(b"").to_le_bytes());
    block.extend_from_slice(&[1, 2, 3, 4, 5]); // 非 4×count

    let candidate = parse_index(&block, 1, 0x20, 0x1000, LEGACY_CRC, false);
    assert_eq!(candidate.entries.len(), 1);
    assert!(!candidate.closed);
    assert!(candidate.reject.is_some());
    assert!(!candidate.full());

    let candidate = parse_index(&block, 1, 0x20, 0x1000, LEGACY_CRC, true);
    assert_eq!(candidate.entries.len(), 1);
    assert!(candidate.reject.is_none());
    assert!(candidate.closed);
    assert!(candidate.full(), "tail bytes must not decide the layout");
}

#[test]
fn loose_policy_ignores_arbitrary_index_tail_end_to_end() {
    use std::fs;

    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp")
        });
    let dir = base.join(format!("yu-vfs-loose-tail-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("loose-tail.ypf");

    let name = br"bg\dot_sq_4.png";
    let payload = b"\x89PNG\r\n\x1a\nloose";
    let mut index = Vec::new();
    index.extend_from_slice(&crc32(name).to_le_bytes());
    index.push(name_len_code(name.len() as u8, 473));
    index.extend(name.iter().map(|b| !*b));
    index.push(2);
    index.push(0);
    index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    index.extend_from_slice(&0u32.to_le_bytes());
    index.extend_from_slice(&adler32(payload).to_le_bytes());

    let tail = [1u8, 2, 3, 4, 5, 6, 7, 8, 9];
    let data_start = (HEADER_LEN + index.len() + tail.len()) as u32;
    let off_pos = 4 + 1 + name.len() + 10;
    index[off_pos..off_pos + 4].copy_from_slice(&data_start.to_le_bytes());

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"YPF\0");
    bytes.extend_from_slice(&473u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&data_start.to_le_bytes());
    bytes.extend_from_slice(&[0u8; 16]);
    bytes.extend_from_slice(&index);
    bytes.extend_from_slice(&tail);
    bytes.extend_from_slice(payload);
    fs::write(&path, &bytes).unwrap();

    assert!(
        YpfSource::open_with_policy(&path, Codec::Cp932, ChecksumPolicy::Strict).is_err(),
        "strict policy must reject arbitrary trailing index bytes"
    );
    let source = YpfSource::open_with_policy(&path, Codec::Cp932, ChecksumPolicy::Loose).unwrap();
    assert!(source.stats().closed);
    assert_eq!(source.entries().len(), 1);
    let key = LookupKey::new(name, Codec::Cp932).unwrap();
    assert_eq!(source.open(&key).unwrap(), payload);

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn open_legacy_profile_end_to_end() {
    use std::fs;

    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp")
        });
    let dir = base.join(format!("yu-vfs-legacy-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("legacy.ypf");

    let name = br"bg\dot_sq_4.png";
    let payload = b"\x89PNG\r\n\x1a\nlegacy";
    let mut index = Vec::new();
    index.extend_from_slice(&crc32(name).to_le_bytes());
    index.push(name_len_code(name.len() as u8, 473));
    index.extend(name.iter().map(|b| !*b));
    index.push(2);

    index.push(0);

    index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    index.extend_from_slice(&0u32.to_le_bytes());

    index.extend_from_slice(&adler32(payload).to_le_bytes());
    let data_start = (HEADER_LEN + index.len()) as u32;
    let meta = 4 + 1 + name.len();
    index[meta + 10..meta + 14].copy_from_slice(&data_start.to_le_bytes());

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"YPF\0");
    bytes.extend_from_slice(&473u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&data_start.to_le_bytes());
    bytes.extend_from_slice(&[0u8; 16]);
    bytes.extend_from_slice(&index);
    bytes.extend_from_slice(payload);
    fs::write(&path, &bytes).unwrap();

    let source = YpfSource::open(&path, Codec::Cp932).unwrap();
    assert_eq!(source.header().version, 473);
    assert_eq!(source.profile().entry_width, EntryWidth::Meta18);
    assert_eq!(source.profile().name_hash, HashAlg::Crc32);
    assert_eq!(source.profile().data_hash, HashAlg::Adler32);
    assert_eq!(
        source.profile().index_size,
        IndexSizeMode::AbsoluteDataStart
    );
    assert_eq!(source.dialect().as_str(), "crc32-u32");
    assert_eq!(source.stats().name_hash_matches, 1);
    let key = LookupKey::new(name, Codec::Cp932).unwrap();
    assert_eq!(source.open(&key).unwrap(), payload);
    assert_eq!(source.file_len(&key), Some(payload.len() as u64));
    source.reset_payload_bytes_read();
    assert_eq!(source.open_range(&key, 8, 6).unwrap(), b"legacy");
    assert_eq!(source.payload_bytes_read(), 6);
    assert_eq!(source.header().data_start, data_start);

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn open_zero_entry_pack_as_empty_mount() {
    use std::fs;

    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp")
        });
    let dir = base.join(format!("yu-vfs-empty-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("config.ypf");

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"YPF\0");
    bytes.extend_from_slice(&486u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&(HEADER_LEN as u32).to_le_bytes());
    bytes.extend_from_slice(&[0u8; 16]);
    assert_eq!(bytes.len(), HEADER_LEN);
    fs::write(&path, &bytes).unwrap();

    let source = YpfSource::open(&path, Codec::Cp932).unwrap();
    assert_eq!(source.dialect(), YpfDialect::Empty);
    assert_eq!(source.dialect().as_str(), "empty");
    assert!(!source.dialect().is_verified());
    assert_eq!(source.header().version, 486);
    assert_eq!(source.header().entry_count, 0);
    assert_eq!(source.header().data_start, HEADER_LEN as u32);
    assert!(source.entries().is_empty());
    assert_eq!(source.stats().parsed_entries, 0);
    assert!(source.stats().closed);
    let key = LookupKey::new(br"ysbin\yst00001.ybn", Codec::Cp932).unwrap();
    assert!(
        source.open(&key).is_err(),
        "an empty pack must not match any entry"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn v004_and_v010_length_tables_are_selectable() {
    let name3 = b"abc";
    let code_v004 = 0xffu8.wrapping_sub(NAME_LEN_TABLE_04[3]);
    let mut block = Vec::new();
    block.extend_from_slice(&murmur2(name3, 0).to_le_bytes());
    block.push(code_v004);
    block.extend(name3.iter().map(|b| !*b));
    block.push(0);
    block.push(0);
    block.extend_from_slice(&3u32.to_le_bytes());
    block.extend_from_slice(&3u32.to_le_bytes());
    block.extend_from_slice(&0x20u32.to_le_bytes());

    block.extend_from_slice(&0u32.to_le_bytes());

    block.extend_from_slice(&murmur2(b"abc", 0).to_le_bytes());

    let mut v004 = MODERN;
    v004.len_map = LenMap::V004;
    let candidate = parse_index(&block, 1, 0x20, 0x100, v004, false);
    assert_eq!(candidate.entries[0].name, name3);
    assert_eq!(candidate.name_hash_matches, 1);
    let candidate = parse_index(&block, 1, 0x20, 0x100, MODERN, false);
    assert_ne!(
        candidate.entries.first().map(|e| e.name.as_slice()),
        Some(name3.as_slice()),
        "V000 must fail to decode"
    );

    let name12 = b"abcdefghijkl";
    let code_v010 = 0xffu8.wrapping_sub(NAME_LEN_TABLE_10[12]);
    let mut block = Vec::new();
    block.extend_from_slice(&murmur2(name12, 0).to_le_bytes());
    block.push(code_v010);
    block.extend(name12.iter().map(|b| !*b));
    block.push(0);
    block.push(0);
    block.extend_from_slice(&12u32.to_le_bytes());
    block.extend_from_slice(&12u32.to_le_bytes());
    block.extend_from_slice(&0x20u32.to_le_bytes());

    block.extend_from_slice(&0u32.to_le_bytes());

    block.extend_from_slice(&murmur2(name12, 0).to_le_bytes());

    let mut v010 = MODERN;
    v010.len_map = LenMap::V010;
    let candidate = parse_index(&block, 1, 0x20, 0x100, v010, false);
    assert_eq!(candidate.entries[0].name, name12);
    assert_eq!(candidate.name_hash_matches, 1);
    let candidate = parse_index(&block, 1, 0x20, 0x100, MODERN, false);
    assert_ne!(
        candidate.entries.first().map(|e| e.name.as_slice()),
        Some(name12.as_slice()),
        "V000 must fail to decode"
    );
}

#[test]
fn embedded_ypf_after_yser_is_opened() {
    use std::fs;

    let name = b"a.txt";
    let payload = b"embedded";
    let mut index = Vec::new();
    index.extend_from_slice(&crc32(name).to_le_bytes());
    index.push(name_len_code(name.len() as u8, 408));
    index.extend(name.iter().map(|b| !*b));
    index.push(0);

    index.push(0);

    index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    index.extend_from_slice(&0u32.to_le_bytes());

    index.extend_from_slice(&adler32(payload).to_le_bytes());
    let data_start = (HEADER_LEN + index.len()) as u32;
    let meta = 4 + 1 + name.len();
    index[meta + 10..meta + 14].copy_from_slice(&data_start.to_le_bytes());

    let mut pack = Vec::new();
    pack.extend_from_slice(b"YPF\0");
    pack.extend_from_slice(&408u32.to_le_bytes());
    pack.extend_from_slice(&1u32.to_le_bytes());
    pack.extend_from_slice(&data_start.to_le_bytes());
    pack.extend_from_slice(&[0u8; 16]);
    pack.extend_from_slice(&index);
    pack.extend_from_slice(payload);

    let ypf_at = 0x110usize;
    let mut exe = vec![0u8; ypf_at];
    exe[..2].copy_from_slice(b"MZ");
    exe[0x100..0x104].copy_from_slice(b"YSER");
    exe[0x104..0x108].copy_from_slice(&0x10u32.to_le_bytes());
    exe.extend_from_slice(&pack);

    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| {
            std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp")
        });
    let dir = base.join(format!("yu-vfs-embedded-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("inst.exe");
    fs::write(&path, &exe).unwrap();

    let source = YpfSource::open(&path, Codec::Cp932).unwrap();
    assert_eq!(source.base_offset(), ypf_at as u64);
    assert_eq!(source.header().version, 408);
    assert_eq!(source.profile().entry_width, EntryWidth::Meta18);
    assert_eq!(source.profile().name_hash, HashAlg::Crc32);
    let key = LookupKey::new(name, Codec::Cp932).unwrap();
    assert_eq!(source.open(&key).unwrap(), payload);

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn compressed_open_prefix_inflates_small_stored_chunk() {
    use std::io::Write as _;

    let mut raw = vec![0u8; 128 * 1024];
    raw[..8].copy_from_slice(b"\x89PNG\r\n\x1a\n");
    let mut state = 0x1234_5678u32;
    for byte in &mut raw[8..] {
        state = state.wrapping_mul(1664525).wrapping_add(1013904223);
        *byte = (state >> 24) as u8;
    }
    let mut encoder = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
    encoder.write_all(&raw).unwrap();
    let compressed = encoder.finish().unwrap();
    assert!(compressed.len() > 32 * 1024);
    assert_eq!(zlib_prefix(&compressed[..4096], 64).unwrap(), raw[..64]);

    let name = b"cg\\big.png";
    let entry_len = 5 + name.len() + ENTRY_META_LEN;
    let data_start = HEADER_LEN + entry_len;
    let mut pack = Vec::new();
    pack.extend_from_slice(&YPF_MAGIC);
    pack.extend_from_slice(&495u32.to_le_bytes());
    pack.extend_from_slice(&1u32.to_le_bytes());
    pack.extend_from_slice(&(data_start as u32).to_le_bytes());
    pack.extend_from_slice(&[0u8; 16]);
    pack.extend_from_slice(&murmur2(name, 0).to_le_bytes());
    pack.push(name_len_code(name.len() as u8, 495));
    pack.extend(name.iter().map(|b| !*b));
    pack.push(2);
    pack.push(1);
    pack.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    pack.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    pack.extend_from_slice(&(data_start as u64).to_le_bytes());
    pack.extend_from_slice(&murmur2(&compressed, 0).to_le_bytes());
    pack.extend_from_slice(&compressed);

    let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/test-tmp")
        .join(format!("yu-vfs-prefix-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("prefix.ypf");
    std::fs::write(&path, &pack).unwrap();
    let source = YpfSource::open(&path, Codec::Cp932).unwrap();
    source.reset_payload_bytes_read();
    let key = LookupKey::new(b"cg/big.png", Codec::Cp932).unwrap();
    assert_eq!(source.open_prefix(&key, 64).unwrap(), raw[..64]);
    assert_eq!(source.payload_bytes_read(), 4096);
    assert!(source.payload_bytes_read() < compressed.len());
    assert_eq!(source.open_range(&key, 10, 32).unwrap(), raw[10..42]);
    assert_eq!(source.file_len(&key), None);
    assert_eq!(source.open(&key).unwrap(), raw);

    let mut corrupt = pack;
    let hash_at = data_start - 4;
    corrupt[hash_at..hash_at + 4].copy_from_slice(&0xdead_beefu32.to_le_bytes());
    let corrupt_path = dir.join("corrupt.ypf");
    std::fs::write(&corrupt_path, corrupt).unwrap();
    let corrupt_source = YpfSource::open(&corrupt_path, Codec::Cp932).unwrap();
    let diag = corrupt_source.open_prefix(&key, raw.len()).unwrap_err();
    assert_eq!(diag.code, yu_diag::code::vfs::YPF_CHECKSUM);
    assert_eq!(corrupt_source.open_prefix(&key, 64).unwrap(), raw[..64]);
    std::fs::remove_dir_all(&dir).ok();
}

#[test]
fn decompress_payload_accepts_wz_marked_zlib() {
    use std::io::Write as _;
    let raw = b"wz payload";
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(1));
    enc.write_all(raw).unwrap();
    let packed = enc.finish().unwrap();
    assert!(packed.len() >= 8);
    let mut wz = packed.clone();
    let d0 = u32::from_le_bytes(packed[0..4].try_into().unwrap()) ^ 0x0040_fb22;
    let d1 = u32::from_le_bytes(packed[4..8].try_into().unwrap()) ^ wz.len() as u32;
    wz[0..4].copy_from_slice(&d0.to_le_bytes());
    wz[4..8].copy_from_slice(&d1.to_le_bytes());
    assert_eq!(wz[0], 0x5a, "WZ marker");

    let out = decompress_payload(&wz, raw.len() as u32, b"t", 0).expect("wz+zlib");
    assert_eq!(out, raw);
}

#[test]
fn decompress_payload_accepts_snappy_fallback() {
    let raw = b"snappy fallback payload";
    let packed = yu_format::snappy::compress(raw);
    let out = decompress_payload(&packed, raw.len() as u32, b"t", 0).expect("snappy");
    assert_eq!(out, raw);

    let err = decompress_payload(&packed, raw.len() as u32 + 1, b"t", 0).unwrap_err();
    assert_eq!(err.code, code::vfs::YPF_DECOMPRESS);
}

#[test]
fn decompress_payload_accepts_zlib_header_without_adler() {
    use std::io::Write as _;
    let raw = b"no-adler zlib payload".repeat(64);
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
    enc.write_all(&raw).unwrap();
    let mut packed = enc.finish().unwrap();
    assert!(looks_like_zlib_header(&packed));
    packed.truncate(packed.len() - 4);

    let out = decompress_payload(&packed, raw.len() as u32, b"t", 0).expect("no-adler zlib");
    assert_eq!(out, raw);

    let err = decompress_payload(&packed, raw.len() as u32 + 1, b"t", 0).unwrap_err();
    assert_eq!(err.code, code::vfs::YPF_DECOMPRESS);
}

#[test]
fn decompress_payload_rejects_standard_zlib_with_bad_adler() {
    use std::io::Write as _;
    let raw = b"adler mismatch payload";
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
    enc.write_all(raw).unwrap();
    let mut packed = enc.finish().unwrap();
    let last = packed.len() - 1;
    packed[last] ^= 0xff;
    assert!(decompress_payload(&packed, raw.len() as u32, b"t", 0).is_err());
}

#[test]
fn decompress_payload_round_trips_zlib_across_sizes_and_levels() {
    use std::io::Write as _;

    let mut state = 0x1234_5678u32;
    let random: Vec<u8> = (0..70_000)
        .map(|_| {
            state = state.wrapping_mul(1664525).wrapping_add(1013904223);
            (state >> 24) as u8
        })
        .collect();
    for size in [0usize, 1, 65_536, 65_537] {
        for level in [0u32, 6] {
            let mut enc =
                flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(level));
            enc.write_all(&random[..size]).unwrap();
            let packed = enc.finish().unwrap();
            assert_eq!(
                decompress_payload(&packed, size as u32, b"t", 0).unwrap(),
                random[..size],
                "size {size} level {level}"
            );
            let truncated = &packed[..packed.len() - 1];
            let err = decompress_payload(truncated, size as u32, b"t", 0).unwrap_err();
            assert_eq!(
                err.code,
                code::vfs::YPF_DECOMPRESS,
                "size {size} level {level}"
            );
        }
    }
}

#[test]
fn xxh32_matches_reference_vectors() {
    assert_eq!(xxh32(b"", 0), 0x02cc_5d05);
    assert_eq!(xxh32(b"a", 0), 0x550d_7456);
    assert_eq!(xxh32(b"abc", 0), 0x32d1_53ff);
}

#[test]
fn hostile_entry_count_does_not_allocate() {
    let block = vec![0u8; 16];
    let candidate = parse_index(&block, 99_999, 0x30, 0x30, MODERN, false);
    assert!(candidate.reject.is_some());
    assert!(
        candidate.entries.len() <= 1,
        "must not preallocate by entryCount"
    );
}
