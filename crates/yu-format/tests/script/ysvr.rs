use yu_format::script::ysvr::Init;
use yu_format::script::ysvr::VarDecls;

#[test]
fn ysvr_474_layout_parses_without_flag_and_rejects_non_474_version() {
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
    assert_eq!(decls.decls.len(), 2);
    assert_eq!(decls.decls[0].flag, 0);
    assert_eq!(decls.decls[0].slot, 10);
    assert_eq!(decls.decls[0].init, Init::Int(400));
    assert_eq!(decls.decls[1].file_id, 7);
    assert_eq!(decls.decls[1].dims, vec![5]);
    assert_eq!(decls.decls[1].init, Init::Str(b"abc".to_vec()));

    let mut bad_version = buf.clone();
    bad_version[4..8].copy_from_slice(&495u32.to_le_bytes());
    assert_eq!(
        VarDecls::parse(&bad_version, b"v495/ysv.ybn").unwrap_err().code,
        yu_format::code::VERSION
    );
}
