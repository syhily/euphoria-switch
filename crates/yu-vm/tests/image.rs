#![allow(clippy::unwrap_used)]

use yu_vm::image::pixel_size;

#[test]
fn png_ihdr() {
    let mut b = b"\x89PNG\r\n\x1a\n\0\0\0\x0dIHDR".to_vec();
    b.extend_from_slice(&800u32.to_be_bytes());
    b.extend_from_slice(&600u32.to_be_bytes());
    b.extend_from_slice(&[8, 6, 0, 0, 0]);
    assert_eq!(pixel_size(&b), Some((800, 600)));
}

#[test]
fn bmp_header() {
    let mut b = vec![0u8; 54];
    b[0] = b'B';
    b[1] = b'M';
    b[18..22].copy_from_slice(&800i32.to_le_bytes());
    b[22..26].copy_from_slice(&(-600i32).to_le_bytes());
    assert_eq!(pixel_size(&b), Some((800, 600)));
}

#[test]
fn gif_header() {
    let mut b = b"GIF89a".to_vec();
    b.extend_from_slice(&800u16.to_le_bytes());
    b.extend_from_slice(&600u16.to_le_bytes());
    assert_eq!(pixel_size(&b), Some((800, 600)));
}

#[test]
fn webp_headers() {
    let mut b = vec![0u8; 40];
    b[..4].copy_from_slice(b"RIFF");
    b[8..12].copy_from_slice(b"WEBP");
    b[12..16].copy_from_slice(b"VP8X");
    b[24..27].copy_from_slice(&(1280u32 - 1).to_le_bytes()[..3]);
    b[27..30].copy_from_slice(&(720u32 - 1).to_le_bytes()[..3]);
    assert_eq!(pixel_size(&b), Some((1280, 720)));

    let mut b = vec![0u8; 40];
    b[..4].copy_from_slice(b"RIFF");
    b[8..12].copy_from_slice(b"WEBP");
    b[12..16].copy_from_slice(b"VP8 ");
    b[23..26].copy_from_slice(&[0x9d, 0x01, 0x2a]);
    b[26..28].copy_from_slice(&1280u16.to_le_bytes());
    b[28..30].copy_from_slice(&720u16.to_le_bytes());
    assert_eq!(pixel_size(&b), Some((1280, 720)));

    let mut b = vec![0u8; 40];
    b[..4].copy_from_slice(b"RIFF");
    b[8..12].copy_from_slice(b"WEBP");
    b[12..16].copy_from_slice(b"VP8L");
    b[20] = 0x2f;
    let bits = 1279u32 | (719u32 << 14);
    b[21..25].copy_from_slice(&bits.to_le_bytes());
    assert_eq!(pixel_size(&b), Some((1280, 720)));

    assert_eq!(pixel_size(b"RIFF\x00\x00\x00\x00WEB"), None);
}

#[test]
fn ydg_header() {
    let mut b = vec![0u8; 0x40];
    b[..12].copy_from_slice(b"YDG\0YU-RIS\0\0");
    b[0x20..0x22].copy_from_slice(&1920u16.to_le_bytes());
    b[0x22..0x24].copy_from_slice(&1080u16.to_le_bytes());
    assert_eq!(pixel_size(&b), Some((1920, 1080)));

    assert_eq!(pixel_size(b"YDG\0YU-RIS\0\0"), None);
    b[0x20..0x22].copy_from_slice(&0u16.to_le_bytes());
    assert_eq!(pixel_size(&b), None);
    b[0x20..0x22].copy_from_slice(&0x2001u16.to_le_bytes());
    assert_eq!(pixel_size(&b), None);
}

#[test]
fn ycg_header() {
    let mut b = vec![0u8; 0x38];
    b[..4].copy_from_slice(b"YCG\0");
    b[0x04..0x08].copy_from_slice(&1280u32.to_le_bytes());
    b[0x08..0x0c].copy_from_slice(&960u32.to_le_bytes());
    assert_eq!(pixel_size(&b), Some((1280, 960)));

    assert_eq!(pixel_size(b"YCG\0"), None);
    b[0x04..0x08].copy_from_slice(&0u32.to_le_bytes());
    assert_eq!(pixel_size(&b), None);
    b[0x04..0x08].copy_from_slice(&0x2001u32.to_le_bytes());
    assert_eq!(pixel_size(&b), None);
}

#[test]
fn jpeg_sof0() {
    let mut b = vec![0xff, 0xd8, 0xff, 0xe0, 0x00, 0x04, 0x00, 0x00];
    b.extend_from_slice(&[0xff, 0xc0, 0x00, 0x11, 0x08]);
    b.extend_from_slice(&600u16.to_be_bytes());
    b.extend_from_slice(&800u16.to_be_bytes());
    b.extend_from_slice(&[3, 1, 0x22, 0, 2, 0x11, 1, 3, 0x11, 1]);
    assert_eq!(pixel_size(&b), Some((800, 600)));
}
