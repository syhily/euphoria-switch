use yu_format::Codec;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;
use yu_vfs::ypf::ChecksumPolicy;
use yu_vfs::ypf::ENTRY_META_LEN;
use yu_vfs::ypf::HEADER_LEN;
use yu_vfs::ypf::YpfSource;
use yu_vfs::ypf::adler32;
use yu_vfs::ypf::crc32;
use yu_vfs::ypf::name_len_code;

fn build_single_entry_pack(name: &[u8], payload: &[u8], compression: u8, payload_hash: u32) -> Vec<u8> {
    let mut index = Vec::new();
    index.extend_from_slice(&crc32(name).to_le_bytes());
    index.push(name_len_code(name.len() as u8));
    index.extend(name.iter().map(|b| !*b));
    index.push(0);
    index.push(compression);
    index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    index.extend_from_slice(&(payload.len() as u32).to_le_bytes());
    index.extend_from_slice(&0u32.to_le_bytes());
    index.extend_from_slice(&payload_hash.to_le_bytes());
    assert_eq!(ENTRY_META_LEN + 5 + name.len(), index.len());
    let data_start = (HEADER_LEN + index.len()) as u32;
    let meta = 4 + 1 + name.len();
    index[meta + 10..meta + 14].copy_from_slice(&data_start.to_le_bytes());

    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"YPF\0");
    bytes.extend_from_slice(&474u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());
    bytes.extend_from_slice(&data_start.to_le_bytes());
    bytes.extend_from_slice(&[0u8; 16]);
    bytes.extend_from_slice(&index);
    bytes.extend_from_slice(payload);
    bytes
}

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
    let mut bytes = build_single_entry_pack(name, payload, 0, adler32(payload));
    let index_len = 5 + name.len() + ENTRY_META_LEN;
    let data_start = (HEADER_LEN + index_len + 4) as u32;
    bytes[12..16].copy_from_slice(&data_start.to_le_bytes());
    let data_off_at = HEADER_LEN + 4 + 1 + name.len() + 10;
    bytes[data_off_at..data_off_at + 4].copy_from_slice(&data_start.to_le_bytes());
    bytes.splice(HEADER_LEN + index_len..HEADER_LEN + index_len, [1u8, 2, 3, 4]);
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
fn open_474_pack_end_to_end() {
    use std::fs;

    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
    let dir = base.join(format!("yu-vfs-474-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("bn.ypf");

    let name = br"bg\dot_sq_4.png";
    let payload = b"\x89PNG\r\n\x1a\ngame474";
    let bytes = build_single_entry_pack(name, payload, 0, adler32(payload));
    fs::write(&path, &bytes).unwrap();

    let source = YpfSource::open(&path, Codec::Cp932).unwrap();
    assert_eq!(source.header().version, 474);
    assert_eq!(source.stats().name_hash_matches, 1);
    let key = LookupKey::new(name, Codec::Cp932).unwrap();
    assert_eq!(source.open(&key).unwrap(), payload);
    assert_eq!(source.file_len(&key), Some(payload.len() as u64));
    source.reset_payload_bytes_read();
    assert_eq!(source.open_range(&key, 8, 7).unwrap(), b"game474");
    assert_eq!(source.payload_bytes_read(), 7);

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
    bytes.extend_from_slice(&474u32.to_le_bytes());
    bytes.extend_from_slice(&0u32.to_le_bytes());
    bytes.extend_from_slice(&(HEADER_LEN as u32).to_le_bytes());
    bytes.extend_from_slice(&[0u8; 16]);
    assert_eq!(bytes.len(), HEADER_LEN);
    fs::write(&path, &bytes).unwrap();

    let source = YpfSource::open(&path, Codec::Cp932).unwrap();
    assert_eq!(source.header().version, 474);
    assert_eq!(source.header().entry_count, 0);
    assert_eq!(source.header().data_start, HEADER_LEN as u32);
    assert_eq!(source.entries(), []);
    assert_eq!(source.stats().parsed_entries, 0);
    assert!(source.stats().closed);
    let key = LookupKey::new(br"ysbin\yst00001.ybn", Codec::Cp932).unwrap();
    assert!(source.open(&key).is_err());

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn loose_policy_accepts_patched_payload_hash() {
    use std::fs;

    let base = std::env::var_os("YURIS_TEST_TMP")
        .map(std::path::PathBuf::from)
        .unwrap_or_else(|| std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../../target/test-tmp"));
    let dir = base.join(format!("yu-vfs-loose-hash-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    let path = dir.join("patched.ypf");
    let bytes = build_single_entry_pack(b"a.bin", b"patched-bytes", 0, 0x1234_5678);
    fs::write(&path, &bytes).unwrap();

    let strict = YpfSource::open_with_policy(&path, Codec::Cp932, ChecksumPolicy::Strict).unwrap();
    assert!(strict.open(&LookupKey::new(b"a.bin", Codec::Cp932).unwrap()).is_err());
    let loose = YpfSource::open_with_policy(&path, Codec::Cp932, ChecksumPolicy::Loose).unwrap();
    assert_eq!(
        loose.open(&LookupKey::new(b"a.bin", Codec::Cp932).unwrap()).unwrap(),
        b"patched-bytes"
    );

    fs::remove_dir_all(&dir).ok();
}

#[test]
fn embedded_ypf_after_yser_is_opened() {
    use std::fs;

    let name = b"a.txt";
    let payload = b"embedded";
    let pack = build_single_entry_pack(name, payload, 0, adler32(payload));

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
    assert_eq!(source.header().version, 474);
    let key = LookupKey::new(name, Codec::Cp932).unwrap();
    assert_eq!(source.open(&key).unwrap(), payload);

    fs::remove_dir_all(&dir).ok();
}
