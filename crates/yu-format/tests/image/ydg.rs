use yu_format::image::ydg::FRAME_TABLE;
use yu_format::image::ydg::MAGIC;
use yu_format::image::ydg::MAX_DIM;
use yu_format::image::ydg::YdgCodec;
use yu_format::image::ydg::decode_qoi;
use yu_format::image::ydg::decode_qoi_into;
use yu_format::image::ydg::dimensions;
use yu_format::image::ydg::parse;

fn qoi_2px() -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"qoif");
    out.extend_from_slice(&2u32.to_be_bytes());
    out.extend_from_slice(&1u32.to_be_bytes());
    out.push(4);
    out.push(0);
    out.push(0xff);
    out.extend_from_slice(&[10, 20, 30, 40]);
    out.push(0xc0);
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
    out
}

#[test]
fn qoi_decodes_rgba_pixels() {
    let img = decode_qoi(&qoi_2px(), (2, 1)).unwrap();
    assert_eq!(img.width, 2);
    assert_eq!(img.height, 1);
    assert_eq!(img.rgba, vec![10, 20, 30, 40, 10, 20, 30, 40]);
}

#[test]
fn qoi_rejects_size_mismatch() {
    assert!(decode_qoi(&qoi_2px(), (3, 1)).is_err());
}

#[test]
fn qoi_accepts_wide_frame_beyond_naive_pixel_cap() {
    let w = 1920u32;
    let h = 270u32;
    let mut out = Vec::new();
    out.extend_from_slice(b"qoif");
    out.extend_from_slice(&w.to_be_bytes());
    out.extend_from_slice(&h.to_be_bytes());
    out.push(4);
    out.push(0);
    let mut left = (w * h) as usize;
    while left > 0 {
        let n = left.min(62);
        out.push(0xc0 | ((n - 1) as u8));
        left -= n;
    }
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
    let img = decode_qoi(&out, (w as u16, h as u16)).unwrap();
    assert_eq!(img.width, w);
    assert_eq!(img.height, h);
    assert_eq!(img.rgba.len(), (w * h * 4) as usize);
}

#[test]
fn ydg_parses_single_frame() {
    let frame = qoi_2px();
    let mut ydg = vec![0u8; FRAME_TABLE + 16];
    ydg[..12].copy_from_slice(&MAGIC);
    ydg[0x14..0x18].copy_from_slice(&((FRAME_TABLE + 16 + frame.len()) as u32).to_le_bytes());
    ydg[0x20..0x22].copy_from_slice(&2u16.to_le_bytes());
    ydg[0x22..0x24].copy_from_slice(&1u16.to_le_bytes());
    ydg[0x30..0x34].copy_from_slice(&1u32.to_le_bytes());
    let off = (FRAME_TABLE + 16) as u32;
    ydg[0x34..0x38].copy_from_slice(&off.to_le_bytes());
    ydg[0x38..0x3c].copy_from_slice(&(frame.len() as u32).to_le_bytes());
    ydg[0x3c] = 0;
    ydg[0x3e..0x40].copy_from_slice(&1u16.to_le_bytes());
    ydg.extend_from_slice(&frame);
    let parsed = parse(&ydg).unwrap();
    assert_eq!(parsed.width, 2);
    assert_eq!(parsed.height, 1);
    assert_eq!(parsed.frames.len(), 1);
    assert_eq!(parsed.frames[0].codec, YdgCodec::Qoi);
    let img = decode_qoi(parsed.frames[0].bytes, (2, 1)).unwrap();
    assert_eq!(img.rgba[0..4], [10, 20, 30, 40]);
}

#[test]
fn qoi_into_writes_strided_rows_and_matches_owned_decode() {
    let mut bytes = Vec::new();
    bytes.extend_from_slice(b"qoif");
    bytes.extend_from_slice(&2u32.to_be_bytes());
    bytes.extend_from_slice(&2u32.to_be_bytes());
    bytes.push(4);
    bytes.push(0);
    for px in [[1, 2, 3, 4], [5, 6, 7, 8], [9, 10, 11, 12], [13, 14, 15, 16]] {
        bytes.push(0xff);
        bytes.extend_from_slice(&px);
    }
    bytes.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
    let owned = decode_qoi(&bytes, (2, 2)).unwrap();
    let mut canvas = vec![0xaau8; 34];
    decode_qoi_into(&bytes, (2, 2), &mut canvas[4..], 12).unwrap();
    assert_eq!(&canvas[4..12], &owned.rgba[..8]);
    assert_eq!(&canvas[16..24], &owned.rgba[8..]);
    assert_eq!(&canvas[12..16], &[0xaa; 4]);
    assert!(canvas[..4].iter().chain(canvas[24..].iter()).all(|&b| b == 0xaa));
    assert!(decode_qoi_into(&bytes, (2, 2), &mut canvas, 8).is_ok());
    assert!(decode_qoi_into(&bytes, (2, 2), &mut canvas, 7).is_err());
    let mut short = vec![0u8; 15];
    assert!(decode_qoi_into(&bytes, (2, 2), &mut short, 8).is_err());
}

#[test]
fn ydg_dimensions_reads_canvas_from_header() {
    let frame = qoi_2px();
    let mut ydg = vec![0u8; FRAME_TABLE + 16];
    ydg[..12].copy_from_slice(&MAGIC);
    ydg[0x14..0x18].copy_from_slice(&((FRAME_TABLE + 16 + frame.len()) as u32).to_le_bytes());
    ydg[0x20..0x22].copy_from_slice(&2u16.to_le_bytes());
    ydg[0x22..0x24].copy_from_slice(&1u16.to_le_bytes());
    assert_eq!(dimensions(&ydg), Some((2, 1)));
    ydg[0x22..0x24].copy_from_slice(&0u16.to_le_bytes());
    assert_eq!(dimensions(&ydg), None);
    ydg[0x20..0x22].copy_from_slice(&(MAX_DIM + 1).to_le_bytes());
    assert_eq!(dimensions(&ydg), None);
    assert_eq!(dimensions(b"YDG\0YU-RIS\0\0"), None);
}
