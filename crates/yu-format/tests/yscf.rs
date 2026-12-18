use yu_format::code;
use yu_format::yscf::*;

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
fn old_layout_uses_0x40_caption() {
    let title = b"old-title";
    let mut buf = base(0x42 + title.len());
    buf[0x40..0x42].copy_from_slice(&(title.len() as u16).to_le_bytes());
    buf[0x42..].copy_from_slice(title);

    let cfg = Yscf::parse(&buf, b"v474/yscfg.ybn").unwrap();
    assert_eq!(cfg.layout, YscfLayout::Old);
    assert_eq!((cfg.width, cfg.height), (1280, 720));
    assert_eq!(cfg.title, title);
    assert_eq!(cfg.file_priority_raw, [0u32; 7]);
}

#[test]
fn old_title_zero_padding_does_not_make_v500_close() {
    let mut buf = base(0x5a);
    buf[0x40..0x42].copy_from_slice(&24u16.to_le_bytes());
    buf[0x42..0x4f].copy_from_slice(b"\xb1\xb3\xb5\xc2Sensation");

    let cfg = Yscf::parse(&buf, b"v474/yscfg.ybn").unwrap();
    assert_eq!(cfg.layout, YscfLayout::Old);
    assert_eq!(cfg.title.len(), 24);
    assert_eq!(&cfg.title[..13], b"\xb1\xb3\xb5\xc2Sensation");
}

#[test]
fn new_layout_uses_0x4c_caption() {
    let title = b"new-title";
    let mut buf = base(0x4e + title.len());
    buf[0x4c..0x4e].copy_from_slice(&(title.len() as u16).to_le_bytes());
    buf[0x4e..].copy_from_slice(title);

    let cfg = Yscf::parse(&buf, b"v495/yscfg.ybn").unwrap();
    assert_eq!(cfg.layout, YscfLayout::New);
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
    assert_eq!(cfg.layout, YscfLayout::New);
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
    assert_eq!(cfg.layout, YscfLayout::New);
    assert_eq!(cfg.title, title);
}

#[test]
fn v500_layout_uses_0x58_caption() {
    let title = b"SampleTitle";
    let mut buf = base(0x5a + title.len());
    buf[4..8].copy_from_slice(&500u32.to_le_bytes());

    buf[0x58..0x5a].copy_from_slice(&(title.len() as u16).to_le_bytes());
    buf[0x5a..].copy_from_slice(title);

    let cfg = Yscf::parse(&buf, b"v500/yscfg.ybn").unwrap();
    assert_eq!(cfg.layout, YscfLayout::V500);
    assert_eq!((cfg.width, cfg.height), (1280, 720));
    assert_eq!(cfg.title, title);
}

#[test]
fn v255_layout_uses_0x30_caption() {
    let title = b"ERIS Ver0.55";
    let mut buf = vec![0u8; 0x32 + title.len()];
    buf[..4].copy_from_slice(b"YSCF");
    buf[4..8].copy_from_slice(&255u32.to_le_bytes());
    buf[0x14..0x18].copy_from_slice(&800u32.to_le_bytes());
    buf[0x18..0x1c].copy_from_slice(&600u32.to_le_bytes());
    buf[0x24..0x28].copy_from_slice(&1u32.to_le_bytes());
    buf[0x30..0x32].copy_from_slice(&(title.len() as u16).to_le_bytes());
    buf[0x32..].copy_from_slice(title);

    let cfg = Yscf::parse(&buf, b"v255/yscfg.ybn").unwrap();
    assert_eq!(cfg.layout, YscfLayout::V255);
    assert_eq!((cfg.width, cfg.height), (800, 600));
    assert_eq!(cfg.title, title);
    assert!(!cfg.layout.has_image_ext_order());
}

#[test]
fn v292_layout_reads_engine_fields() {
    let title = b"ERIS Ver0.92";
    let mut buf = vec![0u8; 0x42 + title.len()];
    buf[..4].copy_from_slice(b"YSCF");
    buf[4..8].copy_from_slice(&292u32.to_le_bytes());
    buf[0x14..0x18].copy_from_slice(&800u32.to_le_bytes());
    buf[0x18..0x1c].copy_from_slice(&600u32.to_le_bytes());
    buf[0x1c..0x24].copy_from_slice(&[1, 2, 3, 4, 5, 0, 0, 0]);
    buf[0x24..0x28].copy_from_slice(&[1, 2, 0, 0]);
    buf[0x2c..0x30].copy_from_slice(&1u32.to_le_bytes());
    buf[0x40..0x42].copy_from_slice(&(title.len() as u16).to_le_bytes());
    buf[0x42..].copy_from_slice(title);

    let cfg = Yscf::parse(&buf, b"v292/yscfg.ybn").unwrap();
    assert_eq!(cfg.layout, YscfLayout::V292);
    assert_eq!((cfg.width, cfg.height), (800, 600));
    assert_eq!(cfg.image_ext_order, [1, 2, 3, 4, 5, 0, 0, 0]);
    assert_eq!(cfg.sound_ext_order, [1, 2, 0, 0]);
    assert_eq!(cfg.file_priority_raw[0], 1);
    assert_eq!(cfg.title, title);
}

#[test]
fn v263_layout_uses_0x3c_caption() {
    let title = b"TestGame";
    let mut buf = vec![0u8; 0x3e + title.len()];
    buf[..4].copy_from_slice(b"YSCF");
    buf[4..8].copy_from_slice(&263u32.to_le_bytes());
    buf[0x14..0x18].copy_from_slice(&800u32.to_le_bytes());
    buf[0x18..0x1c].copy_from_slice(&600u32.to_le_bytes());
    buf[0x1c..0x24].copy_from_slice(&[1, 2, 3, 4, 5, 0, 0, 0]);
    buf[0x24..0x28].copy_from_slice(&[1, 2, 0, 0]);
    buf[0x30..0x34].copy_from_slice(&1u32.to_le_bytes());
    buf[0x3c..0x3e].copy_from_slice(&(title.len() as u16).to_le_bytes());
    buf[0x3e..].copy_from_slice(title);

    let cfg = Yscf::parse(&buf, b"v263/yscfg.ybn").unwrap();
    assert_eq!(cfg.layout, YscfLayout::V263);
    assert_eq!((cfg.width, cfg.height), (800, 600));
    assert_eq!(cfg.image_ext_order, [1, 2, 3, 4, 5, 0, 0, 0]);
    assert_eq!(cfg.sound_ext_order, [1, 2, 0, 0]);
    assert_eq!(cfg.title, title);
}

#[test]
fn multiple_closing_layouts_are_rejected() {
    let mut buf = vec![0u8; 0x42];
    buf[..4].copy_from_slice(b"YSCF");
    buf[0x14..0x18].copy_from_slice(&800u32.to_le_bytes());
    buf[0x18..0x1c].copy_from_slice(&600u32.to_le_bytes());

    let error = Yscf::parse(&buf, b"ambiguous").unwrap_err();
    assert_eq!(error.code, code::YSCF_FIELD);
    assert!(
        error.detail.contains("multiple layouts"),
        "{}",
        error.detail
    );
}
