mod transition2;

pub use transition2::Transition2Params;
pub use transition2::transition2_into;
pub(crate) use transition2::transition2_into_images;
pub use transition2::transition2_pixel;
pub use transition2::transition2_weight_table;
use yu_gfx::ImageAction;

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

pub use yu_gfx::surface::glyph::apply_meido;

fn row_span_rgba(row: &[u8], width: usize) -> (usize, usize) {
    let mut first = usize::MAX;
    let mut last = 0usize;
    for (x, px) in row.chunks_exact(4).take(width).enumerate() {
        if px != [0, 0, 0, 0] {
            if first == usize::MAX {
                first = x;
            }
            last = x;
        }
    }
    (first, last)
}

pub use yu_gfx::surface::merge::alpha_span;

#[inline]
pub fn transition_pixel(from: [u8; 4], to: [u8; 4], weight: u32, scalar_tail: bool) -> [u8; 4] {
    let mut out = [0u8; 4];
    for (c, out) in out.iter_mut().enumerate() {
        let a = i32::from(from[c]);
        let b = i32::from(to[c]);
        let value = if scalar_tail || weight < 128 {
            a + (((b - a) * weight as i32) >> 8)
        } else if weight == 128 {
            (a + b + 1) >> 1
        } else {
            b + (((a - b) * (256 - weight) as i32) >> 8)
        };
        *out = value.clamp(0, 255) as u8;
    }
    out
}

pub fn blend_transition(from: &Texture, to: &Texture, blend: i64, size: Option<(u32, u32)>) -> Texture {
    blend_transition_images(
        crate::soft::render::ImageRef::from_texture(from),
        crate::soft::render::ImageRef::from_texture(to),
        blend,
        size,
    )
}

pub(crate) fn blend_transition_images(
    from: crate::soft::render::ImageRef<'_>,
    to: crate::soft::render::ImageRef<'_>,
    blend: i64,
    size: Option<(u32, u32)>,
) -> Texture {
    let f = (blend.clamp(0, 255) as u32) + 1;
    let (w, h) = size.unwrap_or((to.width, to.height));
    if w == 0 || h == 0 {
        return Texture {
            width: w,
            height: h,
            rgba: Vec::new(),
        };
    }
    let ww = w as usize;
    let mut out = vec![0u8; ww * (h as usize) * 4];
    let fw = from.width as usize;
    let fh = from.height as usize;
    let overlap = fw.min(ww);
    for y in 0..h as usize {
        let Some(to_row) = to.rgba.get(y * ww * 4..(y + 1) * ww * 4) else {
            break;
        };
        let from_row = if y < fh {
            from.rgba.get(y * fw * 4..y * fw * 4 + overlap * 4)
        } else {
            None
        };
        let (mut x0, mut x1) = row_span_rgba(to_row, ww);
        if let Some(from_row) = from_row {
            let (fx0, fx1) = row_span_rgba(from_row, overlap);
            x0 = x0.min(fx0);
            x1 = x1.max(fx1);
        }
        if x0 > x1 {
            continue;
        }
        let x1 = x1.min(ww - 1);
        let out_row = &mut out[y * ww * 4 + x0 * 4..y * ww * 4 + (x1 + 1) * 4];
        let to_span = &to_row[x0 * 4..(x1 + 1) * 4];

        let from_span: Option<&[u8]> = from_row.and_then(|row| {
            let start = (x0 * 4).min(row.len());
            let end = ((x1 + 1) * 4).min(row.len());
            (start < end).then(|| &row[start..end])
        });

        let scalar_tail_x = (ww % 2 == 1).then_some(ww - 1);
        for (i, dst) in out_row.chunks_exact_mut(4).enumerate() {
            let base = i * 4;

            let mut px_to = [0u8; 4];
            let mut px_from = [0u8; 4];
            for c in 0..4 {
                if base + c < to_span.len() {
                    px_to[c] = to_span[base + c];
                }
                px_from[c] = match from_span {
                    Some(span) if base + c < span.len() => span[base + c],
                    _ => 0,
                };
            }
            let scalar_tail = scalar_tail_x == Some(x0 + i);
            dst.copy_from_slice(&transition_pixel(px_from, px_to, f, scalar_tail));
        }
    }
    Texture {
        width: w,
        height: h,
        rgba: out,
    }
}

pub fn transition_into(base: Texture, from: &Texture, to: &Texture, dx: i64, dy: i64, blend: i64) -> Texture {
    transition_into_images(
        base,
        crate::soft::render::ImageRef::from_texture(from),
        crate::soft::render::ImageRef::from_texture(to),
        dx,
        dy,
        blend,
    )
}

pub(crate) fn transition_into_images(
    base: Texture,
    from: crate::soft::render::ImageRef<'_>,
    to: crate::soft::render::ImageRef<'_>,
    dx: i64,
    dy: i64,
    blend: i64,
) -> Texture {
    let dx = dx.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let dy = dy.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let mut out = base;
    let (x_start, y_start, x_end, y_end, ux0, _uy0) = transition_rect(&out, from, dx, dy);
    if x_start >= x_end || y_start >= y_end {
        return out;
    }
    let k = (blend.clamp(0, 255) as u32) + 1;
    let (tw, th) = (to.width as i64, to.height as i64);
    let out_stride = out.width as usize * 4;
    let from_stride = from.width as usize * 4;
    let to_stride = to.width as usize * 4;
    for ty in y_start..y_end {
        let sy = (ty - dy) as usize;
        let fx0 = ux0;
        let from_row = &from.rgba[sy * from_stride + fx0 * 4..][..(x_end - x_start) as usize * 4];
        for i in 0..(x_end - x_start) as usize {
            let sx = fx0 as i64 + i as i64;
            let mut px_to = [0u8; 4];
            if sx < tw && (sy as i64) < th {
                let ti = sy * to_stride + (sx as usize) * 4;
                px_to.copy_from_slice(&to.rgba[ti..ti + 4]);
            }
            let fi = i * 4;
            let mut px_from = [0u8; 4];
            px_from.copy_from_slice(&from_row[fi..fi + 4]);
            let rect_width = (x_end - x_start) as usize;
            let scalar_tail = rect_width % 2 == 1 && i == rect_width - 1;
            let px = transition_pixel(px_from, px_to, k, scalar_tail);
            let di = (ty as usize) * out_stride + ((x_start as usize) + i) * 4;
            out.rgba[di..di + 4].copy_from_slice(&px);
        }
    }
    out
}

pub(super) fn transition_rect(
    base: &Texture,
    from: crate::soft::render::ImageRef<'_>,
    dx: i64,
    dy: i64,
) -> (i64, i64, i64, i64, usize, usize) {
    let x_start = dx.max(0);
    let y_start = dy.max(0);
    let x_end = dx.saturating_add(i64::from(from.width)).min(i64::from(base.width));
    let y_end = dy.saturating_add(i64::from(from.height)).min(i64::from(base.height));
    let ux0 = (x_start - dx) as usize;
    let uy0 = (y_start - dy) as usize;
    (x_start, y_start, x_end.max(x_start), y_end.max(y_start), ux0, uy0)
}

pub fn apply_vertical(texture: &mut Texture) {
    yu_gfx::surface::PixelTransform::Vertical.apply(texture);
}
