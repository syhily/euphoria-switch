use yu_vfs::Codec;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;
use yu_vfs::ypf::ChecksumPolicy;
use yu_vfs::ypf::EntryWidth;
use yu_vfs::ypf::HEADER_LEN;
use yu_vfs::ypf::HashAlg;
use yu_vfs::ypf::IndexSizeMode;
use yu_vfs::ypf::LenMap;
use yu_vfs::ypf::NAME_LEN_TABLE_04;
use yu_vfs::ypf::NAME_LEN_TABLE_10;
use yu_vfs::ypf::YpfDialect;
use yu_vfs::ypf::YpfSource;
use yu_vfs::ypf::adler32;
use yu_vfs::ypf::crc32;
use yu_vfs::ypf::murmur2;
use yu_vfs::ypf::name_len_code;
use yu_vfs::ypf::parse_index;

use crate::MODERN;
#[test]
fn loose_policy_ignores_arbitrary_index_tail_end_to_end() {
    use std::fs;

    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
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
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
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
    assert_eq!(source.profile().index_size, IndexSizeMode::AbsoluteDataStart);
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
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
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
    assert!(source.open(&key).is_err(), "an empty pack must not match any entry");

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
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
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
