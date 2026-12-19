use yu_format::save::yssd::YssdLegacyWriter;
use yu_format::save::yssd::YssdSave;
use yu_format::save::yssd::YssdValue;
use yu_format::save::yssd::YssdValueType;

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
