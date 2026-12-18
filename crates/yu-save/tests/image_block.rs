use yu_save::image_block::*;
use yu_vm::event::CapturedImage;

fn sample(w: u32, h: u32) -> CapturedImage {
    let mut rgba = Vec::with_capacity((w * h * 4) as usize);
    for i in 0..w * h {
        rgba.extend_from_slice(&[(i & 0xff) as u8, 0x40, 0x80, 0xff]);
    }
    CapturedImage {
        width: w,
        height: h,
        rgba,
    }
}

#[test]
fn roundtrip_0495_100x75() {
    let img = sample(100, 75);
    let raw = encode(&img, LAYOUT_0495);
    assert_eq!(raw.len(), 8 + 1600 + 30000);
    assert_eq!(&raw[0..4], &1600u32.to_le_bytes());
    assert_eq!(&raw[4..8], &30000u32.to_le_bytes());
    assert_eq!(decode(&raw).unwrap(), img);
}

#[test]
fn roundtrip_0466_uses_official_descriptor() {
    let img = sample(160, 90);
    let raw = encode(&img, LAYOUT_0466);
    assert_eq!(raw.len(), 8 + 1520 + 160 * 90 * 4);
    assert_eq!(&raw[0..4], &1520u32.to_le_bytes());
    let a = &raw[8..8 + 1520];
    assert_eq!(u32::from_le_bytes(a[0x68..0x6c].try_into().unwrap()), 160);
    assert_eq!(u32::from_le_bytes(a[0x6c..0x70].try_into().unwrap()), 90);
    assert_eq!(decode(&raw).unwrap(), img);
}

#[test]
fn detect_layout_matches_official_generations() {
    for (layout, w, h) in [
        (LAYOUT_0292, 100, 75),
        (LAYOUT_0466, 160, 90),
        (LAYOUT_0479, 137, 102),
        (LAYOUT_0495, 100, 75),
    ] {
        let raw = encode(&sample(w, h), layout);
        assert_eq!(detect_layout(&raw), Some(layout), "{layout:?}");
    }
    assert_eq!(detect_layout(&[0u8; 8]), None);
}

#[test]
fn roundtrip_0292_uses_legacy_descriptor() {
    let img = sample(160, 90);
    let raw = encode(&img, LAYOUT_0292);
    assert_eq!(raw.len(), 8 + 0x2b0 + 160 * 90 * 4);
    assert_eq!(&raw[0..4], &0x2b0u32.to_le_bytes());
    let a = &raw[8..8 + 0x2b0];
    assert_eq!(u32::from_le_bytes(a[0x258..0x25c].try_into().unwrap()), 160);
    assert_eq!(u32::from_le_bytes(a[0x25c..0x260].try_into().unwrap()), 90);

    assert!(a[0x80..0x90].iter().all(|&b| b == 0));
    assert_eq!(decode(&raw).unwrap(), img);
}

#[test]
fn decode_accepts_1536_descriptor_with_0495_wh_offset() {
    let img = sample(112, 84);
    let mut raw = Vec::with_capacity(8 + 1536 + img.rgba.len());
    raw.extend_from_slice(&1536u32.to_le_bytes());
    raw.extend_from_slice(&(img.rgba.len() as u32).to_le_bytes());
    let mut descriptor = vec![0u8; 1536];
    descriptor[0x78..0x7c].copy_from_slice(&112u32.to_le_bytes());
    descriptor[0x7c..0x80].copy_from_slice(&84u32.to_le_bytes());
    raw.extend_from_slice(&descriptor);
    raw.extend_from_slice(&swap_rb(&img.rgba));

    assert_eq!(
        detect_layout(&raw),
        Some(Layout {
            descriptor_len: 1536,
            wh_offset: 0x78,
        })
    );
    assert_eq!(decode(&raw).unwrap(), img);
}

#[test]
fn roundtrip_0479_uses_official_descriptor() {
    let img = sample(137, 102);
    let raw = encode(&img, LAYOUT_0479);
    assert_eq!(raw.len(), 8 + 1536 + 137 * 102 * 4);
    assert_eq!(&raw[0..4], &1536u32.to_le_bytes());
    let a = &raw[8..8 + 1536];
    assert_eq!(u32::from_le_bytes(a[0x70..0x74].try_into().unwrap()), 137);
    assert_eq!(u32::from_le_bytes(a[0x74..0x78].try_into().unwrap()), 102);
    assert_eq!(decode(&raw).unwrap(), img);
}

#[test]
fn roundtrip_v555_uses_1680_descriptor() {
    let img = sample(137, 102);
    let raw = encode(&img, LAYOUT_V555);
    assert_eq!(raw.len(), 8 + 1680 + 137 * 102 * 4);
    assert_eq!(&raw[0..4], &1680u32.to_le_bytes());
    let a = &raw[8..8 + 1680];
    assert_eq!(u32::from_le_bytes(a[0x88..0x8c].try_into().unwrap()), 137);
    assert_eq!(u32::from_le_bytes(a[0x8c..0x90].try_into().unwrap()), 102);
    assert_eq!(decode(&raw).unwrap(), img);

    let body = yu_format::yssd::encode_block_body_zlib9(1, 1, 0, &raw);
    assert_eq!(
        &body[12..14],
        &[0x78, 0xda],
        "v555 image block zlib level 9"
    );
    let clen = u32::from_le_bytes(body[8..12].try_into().unwrap());
    let restored = yu_format::yssd::zlib_decompress(&body[12..], clen, b"image", 3).unwrap();
    assert_eq!(restored, raw);
}

#[test]
fn version_selects_layout_and_unknown_versions_do_not_guess() {
    let img = sample(3, 2);
    assert!(decode(&encode(&img, LAYOUT_0466)).is_ok());
    assert!(decode(&encode(&img, LAYOUT_0479)).is_ok());
    assert!(decode(&encode(&img, LAYOUT_0495)).is_ok());
    assert_eq!(layout_for_container_version(0x00c0), Some(LAYOUT_0466));
    assert_eq!(layout_for_container_version(0x0138), Some(LAYOUT_0479));
    assert_eq!(layout_for_container_version(0x01da), Some(LAYOUT_0495));
    assert_eq!(layout_for_container_version(0x01e0), Some(LAYOUT_0495));
    assert_eq!(layout_for_container_version(0x01e1), Some(LAYOUT_0495));
    assert_eq!(layout_for_container_version(0x01e6), Some(LAYOUT_0495));
    assert_eq!(layout_for_container_version(0x01ef), Some(LAYOUT_0495));
    assert_eq!(layout_for_container_version(0x0555), None);
}

#[test]
fn disk_pixel_order_is_official_bgra() {
    for layout in [LAYOUT_0466, LAYOUT_0479, LAYOUT_0495] {
        let img = CapturedImage {
            width: 2,
            height: 1,
            rgba: vec![0x10, 0x20, 0x30, 0xff, 0x40, 0x50, 0x60, 0x80],
        };
        let raw = encode(&img, layout);
        let b_at = 8 + layout.descriptor_len;
        assert_eq!(
            &raw[b_at..b_at + 8],
            &[0x30, 0x20, 0x10, 0xff, 0x60, 0x50, 0x40, 0x80]
        );
        assert_eq!(decode(&raw).unwrap(), img);
    }
}

#[test]
fn rejects_truncated_or_inconsistent() {
    let img = sample(4, 4);
    for layout in [LAYOUT_0466, LAYOUT_0479, LAYOUT_0495] {
        let mut raw = encode(&img, layout);
        raw.truncate(raw.len() - 1);
        assert!(decode(&raw).is_err());
        let mut raw = encode(&img, layout);
        raw[4..8].copy_from_slice(&7u32.to_le_bytes());
        assert!(decode(&raw).is_err());
    }
}
