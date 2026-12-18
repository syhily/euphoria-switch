use yu_format::code;
use yu_format::container::u32_at;
use yu_format::yssd::*;

#[test]
fn block_codec_parses_host_value() {
    assert_eq!(BlockCodec::parse("zlib"), Ok(BlockCodec::Zlib));
    assert_eq!(BlockCodec::parse(" Snappy "), Ok(BlockCodec::Snappy));
    let error = BlockCodec::parse("lz4").unwrap_err();
    assert!(
        error.contains("zlib|snappy"),
        "the message must list all accepted values: {error}"
    );

    for codec in [BlockCodec::Zlib, BlockCodec::Snappy] {
        assert_eq!(BlockCodec::parse(codec.as_str()), Ok(codec));
    }
}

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
            0x78, 0x01, 0x63, 0x64, 0x80, 0x00, 0x0e, 0x20, 0xc5, 0x0a, 0x65, 0x03, 0x00, 0x00,
            0xb0, 0x00, 0x0f,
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
    let mut writer = YssdWriter::new(0x1234);
    writer.set_block(2, encode_block_body(0, 1, 0x0a43, &payload.to_bytes()));
    writer.set_block(1, encode_block_body(0, 1, 0x0a44, &payload.to_bytes()));
    let bytes = writer.build();
    let save = YssdSave::parse(&bytes, b"synthetic").expect("parse");
    assert_eq!(save.version, 0x1234);
    assert_eq!(save.entries.len(), 2);

    assert_eq!(save.entries[0].dno, 1);
    assert_eq!(save.entries[1].dno, 2);
    assert_eq!(save.entry(2).expect("dno2").var_id, 0x0a43);

    let mut again = YssdWriter::new(0x1234);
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
    assert_eq!(
        YssdValue::parse(&bad, b"t", 7).expect_err("type").code,
        code::COUNT
    );
}

#[test]
fn parse_accepts_any_version_but_checks_structure() {
    let mut bad_magic = vec![b'X', b'S', b'S', b'D'];
    bad_magic.extend_from_slice(&0x1234u32.to_le_bytes());
    bad_magic.extend_from_slice(&[0u8; 8]);
    bad_magic.resize(DEFAULT_TABLE_END, 0);
    assert_eq!(
        YssdSave::parse(&bad_magic, b"t").expect_err("magic").code,
        code::MAGIC
    );

    for version in [0x138u32, 0x1e0, 0x1e1, 0x1ef] {
        let mut bytes = Vec::new();
        bytes.extend_from_slice(b"YSSD");
        bytes.extend_from_slice(&version.to_le_bytes());
        bytes.extend_from_slice(&0u32.to_le_bytes());

        bytes.extend_from_slice(&DEFAULT_OFFSET_TABLE_LEN.to_le_bytes());
        bytes.resize(DEFAULT_TABLE_END, 0);
        let save = YssdSave::parse(&bytes, b"t").expect("a valid structure is accepted");
        assert_eq!(save.version, version);
        assert!(save.entries.is_empty());
    }

    let mut zero = Vec::new();
    zero.extend_from_slice(b"YSSD");
    zero.extend_from_slice(&0x1234u32.to_le_bytes());
    zero.extend_from_slice(&0u32.to_le_bytes());
    zero.extend_from_slice(&0u32.to_le_bytes());
    let empty = YssdSave::parse(&zero, b"t").expect("empty legacy container");
    assert_eq!(empty.layout, YssdLayout::Legacy);
    assert!(empty.entries.is_empty());

    let mut zero_with_count = zero.clone();
    zero_with_count[8..12].copy_from_slice(&1u32.to_le_bytes());
    assert_eq!(
        YssdSave::parse(&zero_with_count, b"t")
            .expect_err("truncated legacy")
            .code,
        code::TRUNCATED
    );
}

#[test]
fn parse_uses_header_capacity_not_a_constant() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"YSSD");
    bytes.extend_from_slice(&0x1e1u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());

    bytes.extend_from_slice(&4u32.to_le_bytes());

    let table_at = bytes.len();
    bytes.resize(table_at + 4 * 4, 0);
    let block_at = bytes.len() as u32;
    bytes[table_at + 4..table_at + 8].copy_from_slice(&block_at.to_le_bytes());
    bytes.extend_from_slice(&2u32.to_le_bytes());

    bytes.push(0);

    bytes.push(1);

    bytes.extend_from_slice(&0x1234u16.to_le_bytes());

    bytes.extend_from_slice(&0u32.to_le_bytes());

    bytes.extend_from_slice(&0u32.to_le_bytes());

    let save = YssdSave::parse(&bytes, b"t").expect("parse");
    assert_eq!(save.entry(2).expect("dno2").var_id, 0x1234);
    assert!(save.entry(1).is_none());
    assert!(save.entry(5).is_none(), "past the table capacity = None");
}

#[test]
fn unused_offset_slots_may_contain_garbage() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"YSSD");
    bytes.extend_from_slice(&0x138u32.to_le_bytes());
    bytes.extend_from_slice(&1u32.to_le_bytes());

    bytes.extend_from_slice(&4u32.to_le_bytes());

    let table_at = bytes.len();
    bytes.resize(table_at + 4 * 4, 0);
    let block_at = bytes.len() as u32;
    bytes[table_at..table_at + 4].copy_from_slice(&block_at.to_le_bytes());
    for slot in 1..4 {
        bytes[table_at + slot * 4..table_at + slot * 4 + 4]
            .copy_from_slice(&0xdead_beefu32.to_le_bytes());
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

#[test]
fn writer_preserves_requested_version() {
    let mut writer = YssdWriter::new(0x1e1);
    writer.set_block(1, encode_block_body(0, 1, 0x0a44, &[0u8; 8]));
    let bytes = writer.build();
    let save = YssdSave::parse(&bytes, b"t").expect("parse");
    assert_eq!(save.version, 0x1e1);
}

#[test]
fn legacy_writer_roundtrips_and_parses_by_structure() {
    let first = YssdValue {
        ty: YssdValueType::Int,
        dims: vec![2],
        data: vec![1u8; 16],
    };
    let second = YssdValue {
        ty: YssdValueType::Str,
        dims: Vec::new(),
        data: {
            let mut out = Vec::new();
            out.extend_from_slice(&3u32.to_le_bytes());
            out.extend_from_slice(b"abc");
            out
        },
    };
    let mut writer = YssdLegacyWriter::new(0x107);
    writer.set_block(2010, 0, 0, 0, second.to_bytes());
    writer.set_block(1, 0, 0, 0, first.to_bytes());
    let bytes = writer.build();

    assert_eq!(&bytes[..4], b"YSSD");
    assert_eq!(u32_at(&bytes, 4), 0x107);
    assert_eq!(u32_at(&bytes, 8), 2);
    assert_eq!(u32_at(&bytes, 0x0c), 0);
    let save = YssdSave::parse(&bytes, b"t").expect("parse legacy");
    assert_eq!(save.layout, YssdLayout::Legacy);
    assert_eq!(
        save.entries.iter().map(|e| e.dno).collect::<Vec<_>>(),
        vec![1, 2010],
        "records are ascending by id"
    );
    assert_eq!(
        save.entry(2010)
            .expect("dno 2010")
            .decompress(b"t")
            .unwrap(),
        second.to_bytes()
    );

    let mut again = YssdLegacyWriter::new(save.version);
    for entry in &save.entries {
        again.set_block(
            entry.dno,
            entry.btype,
            entry.strict,
            entry.var_id,
            entry.decompress(b"t").unwrap(),
        );
    }
    assert_eq!(again.build(), bytes);

    let mut bad = bytes.clone();
    let at = 0x10 + 8 + first.to_bytes().len();

    bad[at..at + 4].copy_from_slice(&1u32.to_le_bytes());
    assert!(YssdSave::parse(&bad, b"t").is_err());
}

#[test]
fn legacy_record_with_unknown_btype_is_rejected() {
    let payload = YssdValue {
        ty: YssdValueType::Int,
        dims: Vec::new(),
        data: 7i64.to_le_bytes().to_vec(),
    };
    let mut writer = YssdLegacyWriter::new(0x107);
    writer.set_block(1, 2, 0, 0, payload.to_bytes());
    let bytes = writer.build();
    let err = YssdSave::parse(&bytes, b"t").expect_err("btype 2 length unknown");
    assert!(err.detail.contains("btype=2"), "{}", err.detail);
}

#[test]
fn legacy_image_record_is_length_closed() {
    let a = vec![0xaau8; 0x2b0];
    let b = vec![0xbbu8; 4 * 3 * 4];
    let mut raw = Vec::new();
    raw.extend_from_slice(&(a.len() as u32).to_le_bytes());
    raw.extend_from_slice(&(b.len() as u32).to_le_bytes());
    raw.extend_from_slice(&a);
    raw.extend_from_slice(&b);
    let mut writer = YssdLegacyWriter::new(0x107);
    let scalar = YssdValue {
        ty: YssdValueType::Int,
        dims: Vec::new(),
        data: 5i64.to_le_bytes().to_vec(),
    };
    writer.set_block(1, 0, 0, 0, scalar.to_bytes());
    writer.set_block(2, 1, 0, 0, raw.clone());
    let bytes = writer.build();
    let save = YssdSave::parse(&bytes, b"t").expect("legacy image record");
    assert_eq!(save.entries.len(), 2);
    assert_eq!(save.entry(2).expect("dno2").btype, 1);
    assert_eq!(save.entry(2).expect("dno2").decompress(b"t").unwrap(), raw);
}
