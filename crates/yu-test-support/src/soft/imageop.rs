mod transition2;

pub use transition2::Transition2Params;
pub use transition2::transition2_into;
pub(crate) use transition2::transition2_into_images;
pub use transition2::transition2_pixel;
pub use transition2::transition2_weight_table;
use yu_gfx::ImageAction;
pub use yu_gfx::surface::glyph::apply_meido;
pub use yu_gfx::surface::merge::alpha_span;
pub use yu_gfx::surface::transition::transition_pixel;

use crate::soft::texture::Texture;

pub fn apply_rect_paint(
    texture: &mut Texture,
    action: ImageAction,
    set: i64,
    region: Option<(i64, i64, i64, i64)>,
) -> Result<(), &'static str> {
    let paint = yu_gfx::surface::Paint::new(&action, set).ok_or("gfx.imageop.not_rectpaint")?;
    paint.apply(texture, region);
    Ok(())
}

pub fn apply_reverse(texture: &mut Texture) {
    yu_gfx::surface::PixelTransform::Reverse.apply(texture);
}

pub fn apply_horizontal(texture: &mut Texture) {
    yu_gfx::surface::PixelTransform::Horizontal.apply(texture);
}

pub fn apply_resize(texture: &mut Texture, x: i64, y: i64, x2: i64, y2: i64) -> Result<(), &'static str> {
    let new_w = i64::from(texture.width) + x + x2;
    let new_h = i64::from(texture.height) + y + y2;

    if new_w < 1 || new_h < 1 {
        return Err("gfx.imageop.resize.invalid");
    }
    let (new_w, new_h) = (new_w as u32, new_h as u32);
    if new_w > 0x2000 {
        return Err("gfx.imageop.resize.too_large");
    }

    let mut out = vec![0u8; (new_w as usize) * (new_h as usize) * 4];
    for px in out.chunks_exact_mut(4) {
        px.copy_from_slice(&[128, 128, 128, 0]);
    }

    for sy in 0..texture.height as i64 {
        let dy = sy + y;
        if dy < 0 || dy >= i64::from(new_h) {
            continue;
        }
        for sx in 0..texture.width as i64 {
            let dx = sx + x;
            if dx < 0 || dx >= i64::from(new_w) {
                continue;
            }
            let si = ((sy as usize) * (texture.width as usize) + sx as usize) * 4;
            let di = ((dy as usize) * (new_w as usize) + dx as usize) * 4;
            out[di..di + 4].copy_from_slice(&texture.rgba[si..si + 4]);
        }
    }
    texture.width = new_w;
    texture.height = new_h;
    texture.rgba = out;
    Ok(())
}

pub fn apply_trim(texture: &mut Texture, mask: i64) {
    let (w, h) = (texture.width, texture.height);
    if w == 0 || h == 0 {
        return;
    }
    let row_clear = |tex: &Texture, y: u32| -> bool {
        let row = (y as usize) * (tex.width as usize) * 4;
        (0..tex.width as usize).all(|x| tex.rgba[row + x * 4 + 3] == 0)
    };
    let col_clear = |tex: &Texture, x: u32| -> bool {
        (0..tex.height as usize).all(|y| tex.rgba[(y * (tex.width as usize) + x as usize) * 4 + 3] == 0)
    };
    let mut top = 0u32;
    let mut bottom = 0u32;
    let mut left = 0u32;
    let mut right = 0u32;
    if mask & 8 != 0 {
        while top < h && row_clear(texture, top) {
            top += 1;
        }
    }
    if mask & 4 != 0 {
        while bottom < h - top && row_clear(texture, h - 1 - bottom) {
            bottom += 1;
        }
    }
    if mask & 2 != 0 {
        while left < w && col_clear(texture, left) {
            left += 1;
        }
    }
    if mask & 1 != 0 {
        while right < w - left && col_clear(texture, w - 1 - right) {
            right += 1;
        }
    }
    let new_w = w.saturating_sub(left + right);
    let new_h = h.saturating_sub(top + bottom);
    if new_w == 0 || new_h == 0 {
        return;
    }
    let mut out = vec![0u8; (new_w as usize) * (new_h as usize) * 4];
    for y in 0..new_h as usize {
        for x in 0..new_w as usize {
            let si = ((y + top as usize) * (w as usize) + (x + left as usize)) * 4;
            let di = (y * (new_w as usize) + x) * 4;
            out[di..di + 4].copy_from_slice(&texture.rgba[si..si + 4]);
        }
    }
    texture.width = new_w;
    texture.height = new_h;
    texture.rgba = out;
}

pub fn blend_transition(from: &Texture, to: &Texture, blend: i64, size: Option<(u32, u32)>) -> Texture {
    yu_gfx::surface::transition::blend_transition(from, to, blend, size)
}

pub(crate) fn blend_transition_images(
    from: crate::soft::render::ImageRef<'_>,
    to: crate::soft::render::ImageRef<'_>,
    blend: i64,
    size: Option<(u32, u32)>,
) -> Texture {
    yu_gfx::surface::transition::blend_transition_images(&from, &to, blend, size)
}

pub(crate) fn transition_into_images(
    base: Texture,
    from: crate::soft::render::ImageRef<'_>,
    to: crate::soft::render::ImageRef<'_>,
    dx: i64,
    dy: i64,
    blend: i64,
) -> Texture {
    yu_gfx::surface::transition::transition_into(base, &from, &to, dx, dy, blend)
}

pub fn apply_vertical(texture: &mut Texture) {
    yu_gfx::surface::PixelTransform::Vertical.apply(texture);
}
