use yu_render::core::texture::decode_asset;

fn qoi(width: u32, height: u32, pixels: &[[u8; 4]]) -> Vec<u8> {
    let mut out = Vec::new();
    out.extend_from_slice(b"qoif");
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.push(4);
    out.push(0);
    for px in pixels {
        out.push(0xff);
        out.extend_from_slice(px);
    }
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
    out
}

#[test]
fn ydg_vertical_tiles_are_assembled_into_one_image() {
    let top = qoi(2, 1, &[[10, 20, 30, 40], [10, 20, 30, 40]]);
    let bottom = qoi(2, 1, &[[50, 60, 70, 80], [50, 60, 70, 80]]);
    let table = 0x34 + 2 * 16;
    let mut ydg = vec![0u8; table];
    ydg[..12].copy_from_slice(b"YDG\0YU-RIS\0\0");
    let total = table + top.len() + bottom.len();
    ydg[0x14..0x18].copy_from_slice(&(total as u32).to_le_bytes());
    ydg[0x20..0x22].copy_from_slice(&2u16.to_le_bytes());
    ydg[0x22..0x24].copy_from_slice(&2u16.to_le_bytes());
    ydg[0x30..0x34].copy_from_slice(&2u32.to_le_bytes());
    ydg[0x34..0x38].copy_from_slice(&(table as u32).to_le_bytes());
    ydg[0x38..0x3c].copy_from_slice(&(top.len() as u32).to_le_bytes());
    ydg[0x3c] = 0;

    ydg[0x3e..0x40].copy_from_slice(&1u16.to_le_bytes());
    let second = table + top.len();
    ydg[0x44..0x48].copy_from_slice(&(second as u32).to_le_bytes());
    ydg[0x48..0x4c].copy_from_slice(&(bottom.len() as u32).to_le_bytes());
    ydg[0x4c] = 0;
    ydg[0x4e..0x50].copy_from_slice(&1u16.to_le_bytes());
    ydg.extend_from_slice(&top);
    ydg.extend_from_slice(&bottom);

    let texture = decode_asset(&ydg, yu_render::core::RenderTuning::default()).expect("decode ydg");
    assert_eq!((texture.width, texture.height), (2, 2));
    assert_eq!(&texture.rgba[0..4], &[10, 20, 30, 40]);
    assert_eq!(&texture.rgba[8..12], &[50, 60, 70, 80]);
}

#[test]
fn decode_normalizes_only_fully_transparent_rgb() {
    let encoded = qoi(3, 1, &[[1, 2, 3, 0], [4, 5, 6, 1], [7, 8, 9, 255]]);
    let texture =
        decode_asset(&encoded, yu_render::core::RenderTuning::default()).expect("decode qoi");
    assert_eq!(texture.rgba, [128, 128, 128, 0, 4, 5, 6, 1, 7, 8, 9, 255]);
}
