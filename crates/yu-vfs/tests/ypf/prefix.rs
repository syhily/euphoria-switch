use std::path::PathBuf;

use yu_diag::code;
use yu_format::Codec;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;
use yu_vfs::ypf::ENTRY_META_LEN;
use yu_vfs::ypf::HEADER_LEN;
use yu_vfs::ypf::YPF_MAGIC;
use yu_vfs::ypf::YpfSource;
use yu_vfs::ypf::adler32;
use yu_vfs::ypf::crc32;
use yu_vfs::ypf::decompress_payload;
use yu_vfs::ypf::name_len_code;
use yu_vfs::ypf::parse_index;
use yu_vfs::ypf::zlib_prefix;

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
    pack.extend_from_slice(&474u32.to_le_bytes());
    pack.extend_from_slice(&1u32.to_le_bytes());
    pack.extend_from_slice(&(data_start as u32).to_le_bytes());
    pack.extend_from_slice(&[0u8; 16]);
    pack.extend_from_slice(&crc32(name).to_le_bytes());
    pack.push(name_len_code(name.len() as u8));
    pack.extend(name.iter().map(|b| !*b));
    pack.push(0);
    pack.push(1);
    pack.extend_from_slice(&(raw.len() as u32).to_le_bytes());
    pack.extend_from_slice(&(compressed.len() as u32).to_le_bytes());
    pack.extend_from_slice(&(data_start as u32).to_le_bytes());
    pack.extend_from_slice(&adler32(&compressed).to_le_bytes());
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
fn decompress_payload_rejects_non_zlib_and_bad_adler() {
    use std::io::Write as _;

    let raw = b"adler mismatch payload";
    let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(6));
    enc.write_all(raw).unwrap();
    let mut packed = enc.finish().unwrap();
    let last = packed.len() - 1;
    packed[last] ^= 0xff;
    assert!(decompress_payload(&packed, raw.len() as u32, b"t", 0).is_err());
    assert!(decompress_payload(b"plain uncompressed", 17, b"t", 0).is_err());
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
            let mut enc = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::new(level));
            enc.write_all(&random[..size]).unwrap();
            let packed = enc.finish().unwrap();
            assert_eq!(
                decompress_payload(&packed, size as u32, b"t", 0).unwrap(),
                random[..size],
                "size {size} level {level}"
            );
            let truncated = &packed[..packed.len() - 1];
            let err = decompress_payload(truncated, size as u32, b"t", 0).unwrap_err();
            assert_eq!(err.code, code::vfs::YPF_DECOMPRESS, "size {size} level {level}");
        }
    }
}

#[test]
fn hostile_entry_count_does_not_allocate() {
    let block = vec![0u8; 16];
    let candidate = parse_index(&block, 99_999, 0x30, 0x30, false);
    assert!(candidate.reject.is_some());
    assert!(candidate.entries.len() <= 1, "must not preallocate by entryCount");
}
