use yu_format::script::yscm::CommandTable;
use yu_format::script::ystb;

#[test]
fn script_containers_reject_non_474_versions() {
    let mut yscm = Vec::new();
    yscm.extend_from_slice(b"YSCM");
    yscm.extend_from_slice(&495u32.to_le_bytes());
    yscm.extend_from_slice(&0u32.to_le_bytes());
    yscm.extend_from_slice(&0u32.to_le_bytes());
    yscm.resize(0x10 + 37 + yu_format::script::yscm::KEY_TABLE_BYTES, 0);
    assert_eq!(
        CommandTable::parse(&yscm, b"ysc.ybn").unwrap_err().code,
        yu_format::code::VERSION
    );

    yscm[4..8].copy_from_slice(&474u32.to_le_bytes());
    assert!(CommandTable::parse(&yscm, b"ysc.ybn").is_ok());

    let mut ystb = vec![0u8; 0x20];
    ystb[..4].copy_from_slice(b"YSTB");
    ystb[4..8].copy_from_slice(&466u32.to_le_bytes());
    assert_eq!(
        ystb::Segments::decrypt(&ystb, &[0u8; 4], b"x").unwrap_err().code,
        yu_format::code::VERSION
    );
}
