use yu_render::core::texture::decode_asset;
use yu_render::core::texture::decode_bmp32_bgra;

#[test]
fn bmp32_asset_decode_preserves_mixed_alpha() {
    let pixels = [
        [10, 20, 30, 0],
        [40, 50, 60, 128],
        [70, 80, 90, 255],
        [100, 110, 120, 0],
    ];
    let bytes = bmp32(2, 2, &pixels);
    let t = decode_asset(&bytes, yu_render::core::RenderTuning::default()).expect("decode bmp32");
    let transparent = t.rgba.chunks_exact(4).filter(|p| p[3] == 0).count();
    let opaque = t.rgba.chunks_exact(4).filter(|p| p[3] == 255).count();
    assert!(
        transparent > 0,
        "the sample should have transparent pixels: {transparent}"
    );
    assert!(opaque > 0, "the sample should have opaque pixels: {opaque}");
}

fn bmp32(w: i32, h: i32, pixels: &[[u8; 4]]) -> Vec<u8> {
    let mut out = vec![0u8; 54];
    out[0..2].copy_from_slice(b"BM");
    let file_len = 54 + pixels.len() * 4;
    out[2..6].copy_from_slice(&(file_len as u32).to_le_bytes());
    out[10..14].copy_from_slice(&54u32.to_le_bytes());
    out[14..18].copy_from_slice(&40u32.to_le_bytes());
    out[18..22].copy_from_slice(&w.to_le_bytes());
    out[22..26].copy_from_slice(&h.to_le_bytes());
    out[26..28].copy_from_slice(&1u16.to_le_bytes());
    out[28..30].copy_from_slice(&32u16.to_le_bytes());
    for px in pixels {
        out.extend_from_slice(px);
    }
    out
}

#[test]
fn bmp32_bi_rgb_uses_alpha_channel() {
    let pixels = [
        [10, 20, 30, 0],
        [40, 50, 60, 128],
        [70, 80, 90, 255],
        [100, 110, 120, 255],
    ];
    let t = decode_bmp32_bgra(&bmp32(2, 2, &pixels)).unwrap().unwrap();
    assert_eq!((t.width, t.height), (2, 2));
    assert_eq!(&t.rgba[0..4], &[90, 80, 70, 255]);
    assert_eq!(&t.rgba[4..8], &[120, 110, 100, 255]);
    assert_eq!(&t.rgba[8..12], &[30, 20, 10, 0]);
    assert_eq!(&t.rgba[12..16], &[60, 50, 40, 128]);

    let opaque = decode_bmp32_bgra(&bmp32(1, 1, &[[1, 2, 3, 0]])).unwrap().unwrap();
    assert_eq!(&opaque.rgba[..], &[3, 2, 1, 255]);
}

fn qoi_rgb_solid(width: u32, height: u32, rgb: [u8; 3]) -> Vec<u8> {
    let mut out = Vec::with_capacity(14 + (width * height * 4) as usize + 8);
    out.extend_from_slice(b"qoif");
    out.extend_from_slice(&width.to_be_bytes());
    out.extend_from_slice(&height.to_be_bytes());
    out.push(3);
    out.push(0);
    for _ in 0..width * height {
        out.push(0xfe);
        out.extend_from_slice(&rgb);
    }
    out.extend_from_slice(&[0, 0, 0, 0, 0, 0, 0, 1]);
    out
}

fn ydg_two_bands(width: u16, heights: [u16; 2], bands: [&[u8]; 2]) -> Vec<u8> {
    let total_h = u32::from(heights[0]) + u32::from(heights[1]);
    let data_start = 0x34 + 32;
    let mut out = vec![0u8; data_start];
    out[..12].copy_from_slice(&yu_format::image::ydg::MAGIC);
    out[0x14..0x18].copy_from_slice(&((data_start + bands[0].len() + bands[1].len()) as u32).to_le_bytes());
    out[0x20..0x22].copy_from_slice(&width.to_le_bytes());
    out[0x22..0x24].copy_from_slice(&(total_h as u16).to_le_bytes());
    out[0x30..0x34].copy_from_slice(&2u32.to_le_bytes());
    for (i, (h, band)) in heights.iter().zip(bands).enumerate() {
        let base = 0x34 + i * 16;
        let off = if i == 0 {
            data_start
        } else {
            data_start + bands[0].len()
        };
        out[base..base + 4].copy_from_slice(&(off as u32).to_le_bytes());
        out[base + 4..base + 8].copy_from_slice(&(band.len() as u32).to_le_bytes());
        out[base + 8] = 0;
        out[base + 0x0a..base + 0x0c].copy_from_slice(&h.to_le_bytes());
        out.extend_from_slice(band);
    }
    out
}

#[test]
fn ydg_two_band_decode_assembles_full_canvas() {
    let top = qoi_rgb_solid(64, 32, [10, 40, 90]);
    let bottom = qoi_rgb_solid(64, 32, [220, 120, 30]);
    let bytes = ydg_two_bands(64, [32, 32], [&top, &bottom]);
    let texture = decode_asset(&bytes, yu_render::core::RenderTuning::default()).expect("decode ydg");
    assert_eq!((texture.width, texture.height), (64, 64));
    assert_eq!(&texture.rgba[..4], &[10, 40, 90, 255]);
    let row = |y: u32| {
        let off = (y * 64 * 4) as usize;
        &texture.rgba[off..off + 4]
    };
    assert_eq!(row(31), &[10, 40, 90, 255]);
    assert_eq!(row(32), &[220, 120, 30, 255]);
    assert_eq!(row(63), &[220, 120, 30, 255]);
}
