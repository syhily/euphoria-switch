use yu_format::Codec;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;
use yu_vfs::ypf::EntryWidth;
use yu_vfs::ypf::HEADER_LEN;
use yu_vfs::ypf::HashAlg;
use yu_vfs::ypf::IndexSizeMode;
use yu_vfs::ypf::LEGACY_ENTRY_META_LEN;
use yu_vfs::ypf::LenMap;
use yu_vfs::ypf::NAME_LEN_TABLE_00;
use yu_vfs::ypf::YpfDialect;
use yu_vfs::ypf::YpfSource;
use yu_vfs::ypf::adler32;
use yu_vfs::ypf::candidate_profiles;
use yu_vfs::ypf::crc32;
use yu_vfs::ypf::murmur2;
use yu_vfs::ypf::murmur2_xor;
use yu_vfs::ypf::name_len_code;
use yu_vfs::ypf::name_len_from_code;
use yu_vfs::ypf::parse_index;

use crate::LEGACY_CRC;
use crate::MODERN;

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
    assert!(profiles.iter().any(|p| p.index_size == IndexSizeMode::RelativeSize));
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
    assert!(
        YpfDialect::HashedLen {
            index_start: 0x20,
            name_key: 0xff
        }
        .is_verified()
    );
    assert!(
        !YpfDialect::HashedLen {
            index_start: 0x24,
            name_key: 0xff
        }
        .is_verified()
    );
    assert!(
        !YpfDialect::HashedLen {
            index_start: 0x20,
            name_key: 0xc9
        }
        .is_verified()
    );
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
    assert!(candidate.full(), "18-byte profile must close and hash-match");
}

#[test]
fn legacy_repack_tail_is_ignored_end_to_end() {
    use std::fs;

    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
    let dir = base.join(format!("yu-vfs-legacy-tail-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("legacy-tail.ypf");

    let entries = [
        (br"bg\dot_sq_4.png".as_slice(), b"\x89PNG\r\n\x1a\nlegacy".as_slice()),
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
    assert!(source.stats().closed, "4×entryCount legacy tail must count as closed");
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
