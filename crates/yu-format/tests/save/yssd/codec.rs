use yu_format::code;
use yu_format::save::yssd::DEFAULT_OFFSET_TABLE_LEN;
use yu_format::save::yssd::DEFAULT_TABLE_END;
use yu_format::save::yssd::VERSION;
use yu_format::save::yssd::YssdSave;
use yu_format::save::yssd::YssdValue;
use yu_format::save::yssd::YssdValueType;
use yu_format::save::yssd::YssdWriter;
use yu_format::save::yssd::encode_block_body;
use yu_format::save::yssd::zlib_compress_level1;
use yu_format::save::yssd::zlib_decompress;

#[test]
fn scalar_int_payload_compresses_to_pinned_zlib_level1() {
    let payload = YssdValue {
        ty: YssdValueType::Int,
        dims: Vec::new(),
        data: 5i64.to_le_bytes().to_vec(),
    };
    let compressed = zlib_compress_level1(&payload.to_bytes());

    assert_eq!(
        compressed,
        [
            0x78, 0x01, 0x63, 0x64, 0x80, 0x00, 0x0e, 0x20, 0xc5, 0x0a, 0x65, 0x03, 0x00, 0x00, 0xb0, 0x00, 0x0f,
        ]
    );
    let back = YssdValue::parse(
        &zlib_decompress(&compressed, payload.to_bytes().len() as u32, b"t", 1).expect("zlib"),
        b"t",
        1,
    )
    .expect("parse");
    assert_eq!(back, payload);
}

#[test]
fn writer_roundtrips_a_synthetic_container() {
    let payload = YssdValue {
        ty: YssdValueType::Int,
        dims: vec![3],
        data: vec![0u8; 24],
    };
    let mut writer = YssdWriter::new();
    writer.set_block(2, encode_block_body(0, 1, 0x0a43, &payload.to_bytes()));
    writer.set_block(1, encode_block_body(0, 1, 0x0a44, &payload.to_bytes()));
    let bytes = writer.build();
    let save = YssdSave::parse(&bytes, b"synthetic").expect("parse");
    assert_eq!(u32::from_le_bytes(bytes[4..8].try_into().unwrap()), VERSION);
    assert_eq!(save.entries.len(), 2);

    assert_eq!(save.entries[0].dno, 1);
    assert_eq!(save.entries[1].dno, 2);
    assert_eq!(save.entry(2).expect("dno2").var_id, 0x0a43);

    let mut again = YssdWriter::new();
    for entry in &save.entries {
        let raw = entry.decompress(b"synthetic").expect("decompress");
        again.set_block(
            entry.dno,
            encode_block_body(entry.btype, entry.strict, entry.var_id, &raw),
        );
    }
    assert_eq!(again.build(), bytes);
}

#[test]
fn value_payload_rejects_bad_shapes() {
    let mut raw = Vec::new();
    raw.extend_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&1u32.to_le_bytes());
    raw.extend_from_slice(&2u32.to_le_bytes());
    raw.extend_from_slice(&8u32.to_le_bytes());
    raw.extend_from_slice(&0i64.to_le_bytes());
    let err = YssdValue::parse(&raw, b"t", 7).expect_err("count mismatch");
    assert_eq!(err.code, code::COUNT);

    let mut bad = Vec::new();
    bad.extend_from_slice(&9u32.to_le_bytes());
    bad.extend_from_slice(&0u32.to_le_bytes());
    bad.extend_from_slice(&0u32.to_le_bytes());
    assert_eq!(YssdValue::parse(&bad, b"t", 7).expect_err("type").code, code::COUNT);
}

#[test]
fn parse_enforces_magic_version_and_offset_table() {
    let mut bad_magic = vec![b'X', b'S', b'S', b'D'];
    bad_magic.extend_from_slice(&VERSION.to_le_bytes());
    bad_magic.extend_from_slice(&[0u8; 8]);
    bad_magic.resize(DEFAULT_TABLE_END, 0);
    assert_eq!(YssdSave::parse(&bad_magic, b"t").expect_err("magic").code, code::MAGIC);

    let mut wrong_version = Vec::new();
    wrong_version.extend_from_slice(b"YSSD");
    wrong_version.extend_from_slice(&0x1e0u32.to_le_bytes());
    wrong_version.extend_from_slice(&0u32.to_le_bytes());
    wrong_version.extend_from_slice(&DEFAULT_OFFSET_TABLE_LEN.to_le_bytes());
    wrong_version.resize(DEFAULT_TABLE_END, 0);
    assert_eq!(
        YssdSave::parse(&wrong_version, b"t").expect_err("version").code,
        code::VERSION
    );

    let mut zero_capacity = Vec::new();
    zero_capacity.extend_from_slice(b"YSSD");
    zero_capacity.extend_from_slice(&VERSION.to_le_bytes());
    zero_capacity.extend_from_slice(&0u32.to_le_bytes());
    zero_capacity.extend_from_slice(&0u32.to_le_bytes());
    zero_capacity.resize(DEFAULT_TABLE_END, 0);
    assert_eq!(
        YssdSave::parse(&zero_capacity, b"t").expect_err("zero capacity").code,
        code::COUNT
    );
}

#[test]
fn unused_offset_slots_may_contain_garbage() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"YSSD");
    bytes.extend_from_slice(&VERSION.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());

    bytes.extend_from_slice(&DEFAULT_OFFSET_TABLE_LEN.to_le_bytes());

    let table_at = bytes.len();
    bytes.resize(DEFAULT_TABLE_END, 0);
    let block_at = bytes.len() as u32;
    bytes[table_at..table_at + 4].copy_from_slice(&block_at.to_le_bytes());
    for slot in 1..4 {
        bytes[table_at + slot * 4..table_at + slot * 4 + 4].copy_from_slice(&0xdead_beefu32.to_le_bytes());
    }
    bytes.extend_from_slice(&1u32.to_le_bytes());

    bytes.push(0);

    bytes.push(1);

    bytes.extend_from_slice(&0x0a44u16.to_le_bytes());

    bytes.extend_from_slice(&0u32.to_le_bytes());

    bytes.extend_from_slice(&0u32.to_le_bytes());

    let save = YssdSave::parse(&bytes, b"t").expect("garbage unused slots must be ignored");
    assert_eq!(save.entries.len(), 1);
    assert_eq!(save.entry(1).expect("dno1").var_id, 0x0a44);
    assert!(save.entry(2).is_none());
}
