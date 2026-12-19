use yu_render::core::texture::decode_asset;
use yu_render::core::texture::decode_bmp32_bgra;

#[test]
fn real_bmp32_sample_preserves_alpha() {
    let Ok(path) = std::env::var("YURIS_SAMPLE_BMP32") else {
        eprintln!("skip: YURIS_SAMPLE_BMP32 not set");
        return;
    };
    let bytes = std::fs::read(&path).expect("read bmp32 sample");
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

#[test]
fn real_title_background_decodes_full_canvas() {
    let Ok(path) = std::env::var("YURIS_SAMPLE_YDG_BACK") else {
        eprintln!("skip: YURIS_SAMPLE_YDG_BACK not set");
        return;
    };
    let bytes = std::fs::read(&path).expect("read ydg sample");
    let texture = decode_asset(&bytes, yu_render::core::RenderTuning::default()).expect("decode");
    assert_eq!((texture.width, texture.height), (1920, 1080));
    let opaque = texture.rgba.chunks_exact(4).filter(|p| p[3] > 0).count();
    assert!(
        opaque > 1920 * 1080 / 2,
        "the background should be mostly opaque: {opaque}"
    );
    let non_black = texture
        .rgba
        .chunks_exact(4)
        .filter(|p| p[0] > 16 || p[1] > 16 || p[2] > 16)
        .count();
    assert!(
        non_black > 1920 * 1080 / 2,
        "the background should be mostly non-black: {non_black}"
    );
}
