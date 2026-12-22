use yu_format::script::yscf::Yscf;

fn base(len: usize) -> Vec<u8> {
    let mut buf = vec![0u8; len];
    buf[..4].copy_from_slice(b"YSCF");
    buf[4..8].copy_from_slice(&474u32.to_le_bytes());
    buf[0x10..0x14].copy_from_slice(&1280u32.to_le_bytes());
    buf[0x14..0x18].copy_from_slice(&720u32.to_le_bytes());
    buf[0x18..0x1c].copy_from_slice(&1u32.to_le_bytes());
    buf[0x28..0x2c].copy_from_slice(&0u32.to_le_bytes());

    buf[0x30..0x34].copy_from_slice(&1u32.to_le_bytes());

    buf[0x34..0x38].copy_from_slice(&1u32.to_le_bytes());

    buf[0x38..0x3c].copy_from_slice(&1u32.to_le_bytes());

    buf
}
#[test]
fn new_layout_uses_0x4c_caption() {
    let title = b"new-title";
    let mut buf = base(0x4e + title.len());
    buf[0x4c..0x4e].copy_from_slice(&(title.len() as u16).to_le_bytes());
    buf[0x4e..].copy_from_slice(title);

    let cfg = Yscf::parse(&buf, b"v495/yscfg.ybn").unwrap();
    assert_eq!(cfg.title, title);
}
