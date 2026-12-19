mod blur;
mod color;
mod merge;
mod noise;

pub use blur::apply_blur;
pub use blur::apply_blur_alpha_mask;
pub use blur::apply_blur_h;
pub use blur::apply_blur_v;
pub use color::apply_akarusa;
pub use color::apply_mono;
pub use color::apply_mosaic;
pub use color::apply_rotation;
pub use color::apply_saido;
pub use merge::apply_bitwise;
pub use merge::apply_bitwise_at;
pub use merge::apply_merge;
pub use merge::apply_merge_at;
pub use merge::apply_merge_at_layers;
pub use merge::apply_merge_layers;
pub use merge::apply_sepia;
pub use noise::RasterAxis;
pub use noise::apply_diffusion;
pub use noise::apply_raster;
pub use noise::apply_whirlpool;

use crate::core::Texture;

fn texel(src: &[u8], w: i64, h: i64, x: i64, y: i64) -> [u8; 4] {
    if x < 0 || y < 0 || x >= w || y >= h {
        return [0, 0, 0, 0];
    }
    let i = (y as usize * w as usize + x as usize) * 4;
    [src[i], src[i + 1], src[i + 2], src[i + 3]]
}

fn luma(px: &[u8]) -> u32 {
    (u32::from(px[0]) * 77 + u32::from(px[1]) * 150 + u32::from(px[2]) * 29) >> 8
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlurChannels {
    Rgb,

    Rgba,

    AlphaMask,
}
