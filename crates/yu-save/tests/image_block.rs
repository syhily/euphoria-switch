#![allow(clippy::unwrap_used)]

use yu_model::event::CapturedImage;
use yu_save::image_block::decode;
use yu_save::image_block::encode;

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
fn image_block_roundtrips_game_474_layout() {
    let img = sample(137, 102);
    let raw = encode(&img);
    assert_eq!(raw.len(), 8 + 0x600 + 137 * 102 * 4);
    assert_eq!(&raw[0..4], &0x600u32.to_le_bytes());
    assert_eq!(&raw[4..8], &(137u32 * 102 * 4).to_le_bytes());
    let a = &raw[8..8 + 0x600];
    assert_eq!(u32::from_le_bytes(a[0x78..0x7c].try_into().unwrap()), 137);
    assert_eq!(u32::from_le_bytes(a[0x7c..0x80].try_into().unwrap()), 102);
    assert_eq!(u16::from_le_bytes(a[0x80..0x82].try_into().unwrap()), 256);
    assert_eq!(a[0x89], 1);
    assert_eq!(
        &raw[8 + 0x600..8 + 0x600 + 4],
        &[img.rgba[2], img.rgba[1], img.rgba[0], img.rgba[3]]
    );
    assert_eq!(decode(&raw).unwrap(), img);
}

#[test]
fn image_block_decode_rejects_mismatched_segments() {
    let img = sample(2, 2);
    let mut raw = encode(&img);
    raw[0..4].copy_from_slice(&0x700u32.to_le_bytes());
    assert!(decode(&raw).is_err());

    let mut bad_wh = encode(&img);
    bad_wh[8 + 0x78..8 + 0x7c].copy_from_slice(&99u32.to_le_bytes());
    assert!(decode(&bad_wh).is_err());
}
