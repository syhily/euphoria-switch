pub use yu_gfx::surface::merge::apply_merge_at_layers;
use yu_render::core::Texture;

pub fn apply_bitwise(lower: &mut Texture, upper: &Texture, xor: bool) {
    apply_bitwise_at(lower, upper, xor, 0, 0);
}

pub fn apply_bitwise_at(lower: &mut Texture, upper: &impl yu_gfx::surface::RgbaView, xor: bool, dx: i64, dy: i64) {
    let (uw, uh, urgba) = (
        upper.rgba_width() as i64,
        upper.rgba_height() as i64,
        upper.rgba_bytes(),
    );
    if uw == 0 || uh == 0 || lower.width == 0 || lower.height == 0 {
        return;
    }
    let x_start = dx.max(0);
    let y_start = dy.max(0);
    let x_end = (dx + uw).min(i64::from(lower.width));
    let y_end = (dy + uh).min(i64::from(lower.height));
    let w = (x_end - x_start).max(0) as u32;
    let h = (y_end - y_start).max(0) as u32;
    let ux0 = (x_start - dx) as u32;
    let uy0 = (y_start - dy) as u32;
    for y in 0..h {
        for x in 0..w {
            let tx = x_start as u32 + x;
            let ty = y_start as u32 + y;
            let ui = (((uy0 + y) * (uw as u32) + (ux0 + x)) * 4) as usize;
            let li = ((ty * lower.width + tx) * 4) as usize;
            for c in 0..3 {
                lower.rgba[li + c] = if xor {
                    lower.rgba[li + c] ^ urgba[ui + c]
                } else {
                    lower.rgba[li + c] & urgba[ui + c]
                };
            }
        }
    }
}

pub fn apply_sepia(texture: &mut Texture) {
    const C_R: i64 = 0x0011_e1400;
    const C_G: i64 = -0x4_6361;
    const C_B: i64 = -0x2c3_3311;
    fn trunc_div_2p20(x: i64) -> i64 {
        let corr = if x < 0 { (1 << 20) - 1 } else { 0 };
        (x + corr) >> 20
    }
    for px in texture.rgba.chunks_exact_mut(4) {
        let (r, g, b) = (i64::from(px[0]), i64::from(px[1]), i64::from(px[2]));
        let base = (117 * b + 601 * g + 306 * r) << 10;
        px[0] = trunc_div_2p20(base + C_R).clamp(0, 255) as u8;
        px[1] = trunc_div_2p20(base + C_G).clamp(0, 255) as u8;
        px[2] = trunc_div_2p20(base + C_B).clamp(0, 255) as u8;
    }
}

pub fn apply_merge(lower: &mut Texture, upper: &Texture, merge2: bool) {
    apply_merge_at(lower, upper, merge2, 0, 0);
}

pub fn apply_merge_layers(
    lower: &mut Texture,
    upper: &Texture,
    merge2: bool,
    src_layer_alpha: u32,
    dst_layer_alpha: u32,
) {
    if src_layer_alpha == 256 && (dst_layer_alpha == 256 || !merge2) {
        apply_merge_at(lower, upper, merge2, 0, 0);
        return;
    }
    apply_merge_at_layers(
        lower,
        upper,
        merge2,
        0,
        0,
        src_layer_alpha,
        if merge2 { dst_layer_alpha } else { 256 },
    );
}

pub fn apply_merge_at(lower: &mut Texture, upper: &Texture, merge2: bool, dx: i64, dy: i64) {
    apply_merge_at_layers(lower, upper, merge2, dx, dy, 256, 256)
}
