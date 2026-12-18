use yu_format::ysvr::*;

#[test]
fn no_flag_layout_parses_v474_shape() {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"YSVR");
    buf.extend_from_slice(&474u32.to_le_bytes());
    buf.extend_from_slice(&2u16.to_le_bytes());

    buf.extend_from_slice(&[1]);
    buf.extend_from_slice(&0u16.to_le_bytes());
    buf.extend_from_slice(&10u16.to_le_bytes());
    buf.extend_from_slice(&[1, 0]);
    buf.extend_from_slice(&400i64.to_le_bytes());

    buf.extend_from_slice(&[2]);
    buf.extend_from_slice(&7u16.to_le_bytes());
    buf.extend_from_slice(&11u16.to_le_bytes());
    buf.extend_from_slice(&[3, 1]);
    buf.extend_from_slice(&5u32.to_le_bytes());
    buf.extend_from_slice(&3u16.to_le_bytes());
    buf.extend_from_slice(b"abc");

    let decls = VarDecls::parse(&buf, b"v474/ysv.ybn").unwrap();
    assert_eq!(decls.version, 474);
    assert_eq!(decls.layout, YsvLayout::NoFlag);
    assert_eq!(decls.decls.len(), 2);
    assert_eq!(
        decls.decls[0].flag, 0,
        "the no-flag layout always has flag 0"
    );
    assert_eq!(decls.decls[0].slot, 10);
    assert_eq!(decls.decls[0].init, Init::Int(400));
    assert_eq!(decls.decls[1].file_id, 7);
    assert_eq!(decls.decls[1].dims, vec![5]);
    assert_eq!(decls.decls[1].init, Init::Str(b"abc".to_vec()));
}

#[test]
fn with_flag_layout_still_parses() {
    let mut buf = Vec::new();
    buf.extend_from_slice(b"YSVR");
    buf.extend_from_slice(&495u32.to_le_bytes());
    buf.extend_from_slice(&1u16.to_le_bytes());
    buf.extend_from_slice(&[1, 2]);

    buf.extend_from_slice(&0u16.to_le_bytes());

    buf.extend_from_slice(&3u16.to_le_bytes());

    buf.extend_from_slice(&[1, 0]);

    buf.extend_from_slice(&9i64.to_le_bytes());

    let decls = VarDecls::parse(&buf, b"v495/ysv.ybn").unwrap();
    assert_eq!(decls.layout, YsvLayout::WithFlag);
    assert_eq!(decls.decls[0].flag, 2);
    assert_eq!(decls.decls[0].init, Init::Int(9));
}
