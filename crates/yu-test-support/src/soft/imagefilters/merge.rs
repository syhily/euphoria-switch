pub use yu_gfx::surface::merge::apply_bitwise_at;
pub use yu_gfx::surface::merge::apply_merge_at_layers;
use yu_render::core::Texture;

pub fn apply_bitwise(lower: &mut Texture, upper: &Texture, xor: bool) {
    apply_bitwise_at(lower, upper, xor, 0, 0);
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
