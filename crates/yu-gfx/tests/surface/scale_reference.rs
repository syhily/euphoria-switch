use yu_gfx::SizeU32;
use yu_gfx::surface::Texture;
use yu_gfx::surface::scale::ScaleProfile;
use yu_gfx::surface::scale::axis;
use yu_gfx::surface::scale::bilinear_pixel;
use yu_gfx::surface::scale::texel;

pub(super) fn reference_nearest(src: &Texture, size: SizeU32, region: [i64; 4]) -> Vec<u8> {
    let [left, top, right, bottom] = region;
    let width = (right - left + 1).max(1);
    let height = (bottom - top + 1).max(1);
    let step_x = (width << 16) / i64::from(size.width);
    let step_y = (height << 16) / i64::from(size.height);
    let mut out = Vec::new();
    for y in 0..size.height {
        let sy = top + ((i64::from(y) * step_y) >> 16);
        for x in 0..size.width {
            let sx = left + ((i64::from(x) * step_x) >> 16);
            out.extend_from_slice(&texel(src, sx, sy));
        }
    }
    out
}

pub(super) fn reference_bilinear(src: &Texture, size: SizeU32, region: [i64; 4], profile: ScaleProfile) -> Vec<u8> {
    let [left, top, right, bottom] = region;
    let mut out = Vec::new();
    for y in 0..size.height {
        let (iy, fy) = axis(top, bottom, size.height, y);
        for x in 0..size.width {
            let (ix, fx) = axis(left, right, size.width, x);
            out.extend_from_slice(&bilinear_pixel(
                texel(src, ix, iy),
                texel(src, ix + 1, iy),
                texel(src, ix, iy + 1),
                texel(src, ix + 1, iy + 1),
                fx as u32,
                fy as u32,
                profile,
            ));
        }
    }
    out
}
