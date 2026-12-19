use std::path::PathBuf;

use yu_diag::code;
use yu_format::Codec;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;
use yu_vfs::ypf::ENTRY_META_LEN;
use yu_vfs::ypf::HEADER_LEN;
use yu_vfs::ypf::YPF_MAGIC;
use yu_vfs::ypf::YpfSource;
use yu_vfs::ypf::decompress_payload;
use yu_vfs::ypf::looks_like_zlib_header;
use yu_vfs::ypf::murmur2;
use yu_vfs::ypf::name_len_code;
use yu_vfs::ypf::parse_index;
use yu_vfs::ypf::xxh32;
use yu_vfs::ypf::zlib_prefix;

use crate::MODERN;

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
    assert!(candidate.entries.len() <= 1, "must not preallocate by entryCount");
}
