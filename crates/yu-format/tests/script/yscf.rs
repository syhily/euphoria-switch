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
#[test]
fn lenient_clamps_oversized_title_to_file_tail() {
    let title = b"\xb9\xe2\xd2\xed\xd5\xbd\xbc\xa7 ExS-TiA finale";
    let mut buf = base(0x4e + title.len());
    buf[0x4c..0x4e].copy_from_slice(&0x00ffu16.to_le_bytes());
    buf[0x4e..].copy_from_slice(title);

    let err = Yscf::parse(&buf, b"repack/yscfg.ybn").unwrap_err();
    assert!(
        err.to_string().contains("title length 255 exceeds 0x80"),
        "strict mode must still reject: {err}"
    );

    let cfg = Yscf::parse_lenient(&buf, b"repack/yscfg.ybn").unwrap();
    assert_eq!(cfg.title, title);
    assert_eq!((cfg.width, cfg.height), (1280, 720));
}
#[test]
fn lenient_ignores_tail_junk_and_picks_titled_layout() {
    let title = b"REPACKED";
    let junk = b"JUNK\x01";
    let mut buf = base(0x4e + title.len() + junk.len());
    buf[0x4c..0x4e].copy_from_slice(&(title.len() as u16).to_le_bytes());
    buf[0x4e..0x4e + title.len()].copy_from_slice(title);
    buf[0x4e + title.len()..].copy_from_slice(junk);

    assert!(
        Yscf::parse(&buf, b"repack-tail/yscfg.ybn").is_err(),
        "strict mode must still require zero trailing bytes"
    );
    let cfg = Yscf::parse_lenient(&buf, b"repack-tail/yscfg.ybn").unwrap();
    assert_eq!(cfg.title, title);
}
