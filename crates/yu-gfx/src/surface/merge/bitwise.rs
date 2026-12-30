use crate::surface::RgbaView;
use crate::surface::Texture;

pub fn apply_bitwise_at(lower: &mut Texture, upper: &impl RgbaView, xor: bool, dx: i64, dy: i64) {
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
