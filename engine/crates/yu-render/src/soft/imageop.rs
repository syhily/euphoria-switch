use yu_gfx::ImageAction;

use crate::soft::texture::Texture;

pub fn apply_rect_paint(
    texture: &mut Texture,
    action: ImageAction,
    set: i64,
    region: Option<(i64, i64, i64, i64)>,
) -> Result<(), &'static str> {
    let mode = match action {
        ImageAction::RectPaint => 1,
        ImageAction::RectPaint2 => 2,
        ImageAction::RectPaint3 => 3,
        _ => return Err("gfx.imageop.not_rectpaint"),
    };
    if texture.width == 0 || texture.height == 0 {
        return Ok(());
    }
    let (x0, y0, x1, y1) = match region {
        Some((x, y, x2, y2)) => (x, y, x2, y2),
        None => (
            0,
            0,
            i64::from(texture.width) - 1,
            i64::from(texture.height) - 1,
        ),
    };
    if x1 < x0 || y1 < y0 {
        return Ok(());
    }
    let x0 = x0.max(0) as u32;
    let y0 = y0.max(0) as u32;
    let x1 = x1.min(i64::from(texture.width) - 1);
    let y1 = y1.min(i64::from(texture.height) - 1);
    if x1 < i64::from(x0) || y1 < i64::from(y0) {
        return Ok(());
    }
    let x1 = x1 as u32;
    let y1 = y1 as u32;
    let set = set as u32;

    for y in y0..=y1 {
        let row = (y as usize) * (texture.width as usize) * 4;
        for x in x0..=x1 {
            let i = row + (x as usize) * 4;
            match mode {
                1 => {
                   
                    texture.rgba[i] = ((set >> 16) & 0xFF) as u8;
                    texture.rgba[i + 1] = ((set >> 8) & 0xFF) as u8;
                    texture.rgba[i + 2] = (set & 0xFF) as u8;
                    texture.rgba[i + 3] = 0xFF;
                }
                2 => {
                   
                    texture.rgba[i + 3] = (set & 0xFF) as u8;
                }
                _ => {
                   
                    texture.rgba[i] = ((set >> 16) & 0xFF) as u8;
                    texture.rgba[i + 1] = ((set >> 8) & 0xFF) as u8;
                    texture.rgba[i + 2] = (set & 0xFF) as u8;
                    texture.rgba[i + 3] = ((set >> 24) & 0xFF) as u8;
                }
            }
        }
    }
    Ok(())
}

pub fn apply_reverse(texture: &mut Texture) {
    for px in texture.rgba.chunks_exact_mut(4) {
        px[0] = 255 - px[0];
        px[1] = 255 - px[1];
        px[2] = 255 - px[2];
    }
}

pub fn apply_horizontal(texture: &mut Texture) {
    let w = texture.width as usize;
    if w < 2 {
        return;
    }
    let stride = w * 4;
    for row in texture.rgba.chunks_exact_mut(stride) {
        for x in 0..(w / 2) {
            let a = x * 4;
            let b = (w - 1 - x) * 4;
            for c in 0..4 {
                row.swap(a + c, b + c);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tex(w: u32, h: u32, px: [u8; 4]) -> Texture {
        Texture {
            width: w,
            height: h,
            rgba: px
                .iter()
                .copied()
                .cycle()
                .take((w * h * 4) as usize)
                .collect(),
        }
    }

    #[test]
    fn rectpaint_sets_rgb_and_forces_opaque_alpha() {
        let mut t = tex(1, 1, [10, 20, 30, 0]);
        apply_rect_paint(&mut t, ImageAction::RectPaint, 0x00112233, None).unwrap();
       
        assert_eq!(t.pixel(0, 0), Some([0x11, 0x22, 0x33, 0xFF]));
    }

    #[test]
    fn rectpaint2_changes_only_alpha() {
        let mut t = tex(1, 1, [10, 20, 30, 255]);
        apply_rect_paint(&mut t, ImageAction::RectPaint2, 0x80, None).unwrap();
        assert_eq!(t.pixel(0, 0), Some([10, 20, 30, 0x80]));
    }

    #[test]
    fn rectpaint3_writes_argb() {
        let mut t = tex(1, 1, [0, 0, 0, 0]);
        apply_rect_paint(&mut t, ImageAction::RectPaint3, 0x8040C020, None).unwrap();
        assert_eq!(t.pixel(0, 0), Some([0x40, 0xC0, 0x20, 0x80]));
    }

    #[test]
    fn rectpaint_region_is_inclusive_and_clipped() {
        let mut t = tex(4, 4, [0, 0, 0, 255]);
        apply_rect_paint(
            &mut t,
            ImageAction::RectPaint3,
            0xFF00FF00,
            Some((1, 1, 2, 2)),
        )
        .unwrap();
        assert_eq!(t.pixel(0, 0), Some([0, 0, 0, 255]));
        assert_eq!(t.pixel(1, 1), Some([0, 255, 0, 255]));
        assert_eq!(t.pixel(2, 2), Some([0, 255, 0, 255]));
        assert_eq!(t.pixel(3, 3), Some([0, 0, 0, 255]));

        let mut t = tex(2, 2, [0, 0, 0, 255]);
        apply_rect_paint(
            &mut t,
            ImageAction::RectPaint3,
            0xFFFF0000,
            Some((-5, -5, 99, 99)),
        )
        .unwrap();
        assert_eq!(t.pixel(0, 0), Some([255, 0, 0, 255]));
        assert_eq!(t.pixel(1, 1), Some([255, 0, 0, 255]));
    }
}

#[cfg(test)]
mod scale_tests {
    use crate::core::scale_region;
    use crate::soft::texture::Texture;

    #[test]
    fn nearest_maps_with_integer_division() {
        let src = Texture {
            width: 2,
            height: 2,
            rgba: vec![1, 2, 3, 255, 4, 5, 6, 255, 7, 8, 9, 255, 10, 11, 12, 255],
        };
        let out = scale_region(&src, 4, 4, None, false);
        assert_eq!(out.width, 4);
       
        assert_eq!(&out.rgba[0..4], &[1, 2, 3, 255]);
        assert_eq!(&out.rgba[8..12], &[4, 5, 6, 255]);
       
        assert_eq!(&out.rgba[32..36], &[7, 8, 9, 255]);
    }

    #[test]
    fn region_is_inclusive() {
        let src = Texture {
            width: 4,
            height: 1,
            rgba: vec![1, 0, 0, 255, 2, 0, 0, 255, 3, 0, 0, 255, 4, 0, 0, 255],
        };
        let out = scale_region(&src, 3, 1, Some((1, 0, 2, 0)), false);
        assert_eq!(&out.rgba[0..4], &[2, 0, 0, 255]);
        assert_eq!(&out.rgba[8..12], &[3, 0, 0, 255]);
    }
}

pub fn apply_resize(
    texture: &mut Texture,
    x: i64,
    y: i64,
    x2: i64,
    y2: i64,
) -> Result<(), &'static str> {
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

pub fn apply_meido(texture: &mut Texture, set: i64) {
    let set = set as u32;
    let gain = [
        ((set >> 16) & 0xFF) as u32,
        ((set >> 8) & 0xFF) as u32,
        (set & 0xFF) as u32,
    ];
    for px in texture.rgba.chunks_exact_mut(4) {
        for c in 0..3 {
            let v = (u32::from(px[c]) * gain[c]) / 0x80;
            px[c] = v.min(255) as u8;
        }
    }
}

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

pub fn alpha_span(row: &[u8], width: usize) -> (usize, usize) {
    let mut first = usize::MAX;
    let mut last = 0usize;
    for (x, px) in row.chunks_exact(4).take(width).enumerate() {
        if px[3] != 0 {
            if first == usize::MAX {
                first = x;
            }
            last = x;
        }
    }
    (first, last)
}

#[inline]
fn lerp_weighted(from: [u8; 4], to: [u8; 4], weight: u32) -> [u8; 4] {
   
    let wf = u32::from(from[3]) * (256 - weight);
    let wt = u32::from(to[3]) * weight;
    let den = wf + wt;
    if den == 0 {
        return [0, 0, 0, 0];
    }
    let mut out = [0u8; 4];
    for c in 0..3 {
        let num = u32::from(from[c]) * wf + u32::from(to[c]) * wt;
       
        out[c] = ((num + den / 2) / den).min(255) as u8;
    }
    out[3] = ((den + 128) >> 8).min(255) as u8;
    out
}

pub fn blend_transition(from: &Texture, to: &Texture, blend: i64) -> Texture {
   
   
   
   
   
   
   
   
   
   
   
    let f = (blend.clamp(0, 255) as u32) + 1;
    let (w, h) = (to.width, to.height);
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
            dst.copy_from_slice(&lerp_weighted(px_from, px_to, f));
        }
    }
    Texture {
        width: w,
        height: h,
        rgba: out,
    }
}

pub fn transition_into(
    base: Texture,
    from: &Texture,
    to: &Texture,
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
            let px = lerp_weighted(px_from, px_to, k);
            let di = (ty as usize) * out_stride + ((x_start as usize) + i) * 4;
            out.rgba[di..di + 4].copy_from_slice(&px);
        }
    }
    out
}

#[allow(clippy::too_many_arguments)]
pub fn transition2_into(
    base: Texture,
    from: &Texture,
    to: &Texture,
    mask: &Texture,
    dx: i64,
    dy: i64,
    set: i64,
    set2: i64,
) -> Texture {
    let dx = dx.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let dy = dy.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let mut out = base;
    let (x_start, y_start, x_end, y_end, ux0, _uy0) = transition_rect(&out, from, dx, dy);
    if x_start >= x_end || y_start >= y_end {
        return out;
    }
    let set = set.clamp(0, 255);
    let out_stride = out.width as usize * 4;
    let from_stride = from.width as usize * 4;
    let to_stride = to.width as usize * 4;
    let mask_stride = mask.width as usize * 4;
    let table = transition2_weight_table(256 - set as i32, set2);
    let copy_from = set == 0;
    let copy_to = set >= 255;
    for ty in y_start..y_end {
        let sy = (ty - dy) as usize;
        let w = (x_end - x_start) as usize;
        let frow = &from.rgba[sy * from_stride + ux0 * 4..][..w * 4];
       
       
        let trow = if sy < to.height as usize && ux0 < to.width as usize {
            let start = sy * to_stride + ux0 * 4;
            let avail = (to.width as usize - ux0) * 4;
            Some(&to.rgba[start..start + avail.min(w * 4)])
        } else {
            None
        };
        let mrow = if sy < mask.height as usize && ux0 < mask.width as usize {
            let start = sy * mask_stride + ux0 * 4;
            let avail = (mask.width as usize - ux0) * 4;
            Some(&mask.rgba[start..start + avail.min(w * 4)])
        } else {
            None
        };
        for i in 0..w {
            let fi = i * 4;
            let mut px_a = [0u8; 4];
            px_a.copy_from_slice(&frow[fi..fi + 4]);
            let mut px_b = [0u8; 4];
            if let Some(row) = trow {
                if fi + 4 <= row.len() {
                    px_b.copy_from_slice(&row[fi..fi + 4]);
                }
            }
            let px = if copy_from {
                px_a
            } else if copy_to {
                px_b
            } else {
                let mb = mrow
                    .and_then(|row| (fi + 4 <= row.len()).then(|| row[fi + 2]))
                    .unwrap_or(0);
                transition2_pixel(px_a, px_b, table[mb as usize])
            };
            let di = (ty as usize) * out_stride + ((x_start as usize) + i) * 4;
            out.rgba[di..di + 4].copy_from_slice(&px);
        }
    }
    out
}

fn transition_rect(
    base: &Texture,
    from: &Texture,
    dx: i64,
    dy: i64,
) -> (i64, i64, i64, i64, usize, usize) {
    let x_start = dx.max(0);
    let y_start = dy.max(0);
    let x_end = dx
        .saturating_add(i64::from(from.width))
        .min(i64::from(base.width));
    let y_end = dy
        .saturating_add(i64::from(from.height))
        .min(i64::from(base.height));
    let ux0 = (x_start - dx) as usize;
    let uy0 = (y_start - dy) as usize;
    (x_start, y_start, x_end.max(x_start), y_end.max(y_start), ux0, uy0)
}

fn transition2_weight_table(k: i32, set2: i64) -> [i32; 256] {
    let s2 = set2.clamp(0, 256) as i32;
    let mut table = [0i32; 256];
    if s2 == 256 {
       
        let set = 256 - k;
        for (j, w) in table.iter_mut().enumerate() {
            *w = if (j as i32) < set { 0 } else { 256 };
        }
        return table;
    }
    let mut acc = 0i32;
    for w in table.iter_mut() {
        let mut v = (acc >> 1) + ((s2 >> 1) * k) + (s2 * -128) + k;
        if v > 255 {
            v = 255;
        }
        *w = v + 1;
        acc = acc.wrapping_add(s2);
    }
    table
}

fn transition2_pixel(a: [u8; 4], b: [u8; 4], w: i32) -> [u8; 4] {
    if w < 2 {
        return b;
    }
    let mut out = [0u8; 4];
    for c in 0..4 {
        let v = i32::from(b[c]) - (((i32::from(b[c]) - i32::from(a[c])) * w) >> 8);
        out[c] = v as u8;
    }
    out
}

#[cfg(test)]
mod blend_tests {
    use super::*;

    fn tex(w: u32, h: u32, px: [u8; 4]) -> Texture {
        Texture {
            width: w,
            height: h,
            rgba: px.iter().copied().cycle().take((w * h * 4) as usize).collect(),
        }
    }

    fn solid(w: u32, h: u32, px: [u8; 4]) -> Texture {
        tex(w, h, px)
    }

   
   
   
   
   
    #[test]
    fn blend_transition_endpoints_and_midpoint() {
        let from = tex(1, 1, [0, 0, 0, 255]);
        let to = tex(1, 1, [200, 100, 50, 255]);
       
        assert_eq!(
            blend_transition(&from, &to, 0).rgba,
            vec![1, 0, 0, 255],
            "k=1 is almost all old image but not zero (official `iVar6+1` semantics)"
        );
        assert_eq!(
            blend_transition(&from, &to, 255).rgba,
            vec![200, 100, 50, 255],
            "SET=255 → k=256 = bit-exact new image"
        );
        assert_eq!(
            blend_transition(&from, &to, 400).rgba,
            vec![200, 100, 50, 255],
            "SET over the cap also clamps to k=256"
        );
       
        assert_eq!(
            blend_transition(&from, &to, 128).rgba,
            vec![101, 50, 25, 255],
            "midpoints round, not truncate"
        );
    }

   
   
   
    #[test]
    fn blend_transition_uses_to_size_and_zero_pads_from() {
        let from = tex(1, 1, [255, 255, 255, 255]);
        let to = tex(2, 1, [0, 0, 0, 0]);
        let out = blend_transition(&from, &to, 0);
        assert_eq!((out.width, out.height), (2, 1));
        assert_eq!(out.rgba.len(), 8);
       
       
        assert_eq!(&out.rgba[0..4], &[255, 255, 255, 254]);
        assert_eq!(&out.rgba[4..8], &[0, 0, 0, 0]);
    }

   
   
   
   
   
    #[test]
    fn blend_transition_ignores_white_transparent_pixels() {
       
        let from = tex(1, 1, [255, 255, 255, 0]);
        let to = tex(1, 1, [34, 2, 16, 26]);
        let out = blend_transition(&from, &to, 204);
       
        assert_eq!(
            out.rgba,
            vec![34, 2, 16, 21],
            "an all-transparent source's RGB must not join the blend (got {:?})",
            out.rgba
        );
       
        let rev = blend_transition(&to, &from, 204);
        assert_eq!(rev.rgba, vec![34, 2, 16, 5], "an all-transparent target only lowers alpha");
    }

   
   
   
   
    fn blend_reference(from: &Texture, to: &Texture, blend: i64) -> Texture {
        let f = (blend.clamp(0, 255) as u32) + 1;
        let (w, h) = (to.width, to.height);
        let mut out = vec![0u8; (w as usize) * (h as usize) * 4];
        for y in 0..h as usize {
            for x in 0..w as usize {
                let d = (y * w as usize + x) * 4;
                let ti = if d + 4 <= to.rgba.len() { d } else { 0 };
                let fi = if x < from.width as usize && y < from.height as usize {
                    (y * from.width as usize + x) * 4
                } else {
                    usize::MAX
                };
                let mut px_to = [0u8; 4];
                let mut px_from = [0u8; 4];
                for c in 0..4 {
                    px_to[c] = to.rgba.get(ti + c).copied().unwrap_or(0);
                    px_from[c] = if fi == usize::MAX {
                        0
                    } else {
                        from.rgba.get(fi + c).copied().unwrap_or(0)
                    };
                }
                out[d..d + 4].copy_from_slice(&lerp_weighted(px_from, px_to, f));
            }
        }
        Texture {
            width: w,
            height: h,
            rgba: out,
        }
    }

   
    #[test]
    fn blend_transition_span_optimization_is_bit_exact() {
        let mut seed = 0x1234_5678_9abc_def0u64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for case in 0..64 {
            let tw = 1 + (next() % 37) as u32;
            let th = 1 + (next() % 29) as u32;
            let fw = 1 + (next() % 41) as u32;
            let fh = 1 + (next() % 33) as u32;
            let mut to = Texture {
                width: tw,
                height: th,
                rgba: vec![0; (tw * th * 4) as usize],
            };
            let mut from = Texture {
                width: fw,
                height: fh,
                rgba: vec![0; (fw * fh * 4) as usize],
            };
            for byte in to.rgba.iter_mut() {
                *byte = (next() % 256) as u8;
            }
            for byte in from.rgba.iter_mut() {
                *byte = (next() % 256) as u8;
            }
           
            if case % 3 == 0 {
                let y = (next() % th as u64) as usize;
                for byte in &mut to.rgba[y * tw as usize * 4..(y + 1) * tw as usize * 4] {
                    *byte = 0;
                }
            }
            let blend = (next() % 257) as i64;
            assert_eq!(
                blend_transition(&from, &to, blend),
                blend_reference(&from, &to, blend),
                "case {case} (to {tw}x{th}, from {fw}x{fh}, blend {blend})"
            );
        }
    }

   
    #[test]
    fn transition_into_writes_only_anchored_rect() {
        let base = solid(4, 4, [10, 20, 30, 255]);
        let from = solid(2, 2, [0, 0, 0, 255]);
        let to = solid(2, 2, [200, 100, 50, 255]);
       
        let out = transition_into(base.clone(), &from, &to, 1, 1, 255);
        let px = |x: usize, y: usize| {
            let i = (y * 4 + x) * 4;
            &out.rgba[i..i + 4]
        };
        assert_eq!(px(1, 1), &[200, 100, 50, 255]);
        assert_eq!(px(2, 2), &[200, 100, 50, 255]);
        assert_eq!(px(0, 0), &[10, 20, 30, 255], "outside the rect keeps the target's old pixels");
        assert_eq!(px(3, 3), &[10, 20, 30, 255]);
       
        let out = transition_into(base.clone(), &from, &to, -1, -1, 255);
        let px = |x: usize, y: usize| {
            let i = (y * 4 + x) * 4;
            &out.rgba[i..i + 4]
        };
        assert_eq!(px(0, 0), &[200, 100, 50, 255], "source (1,1) lands at target (0,0)");
        assert_eq!(px(3, 0), &[10, 20, 30, 255], "outside the rect is unchanged");
    }

   
    #[test]
    fn transition2_endpoints_copy_sources() {
        let base = solid(2, 2, [1, 2, 3, 4]);
        let from = solid(2, 2, [200, 0, 0, 255]);
        let to = solid(2, 2, [0, 100, 0, 128]);
        let mask = solid(2, 2, [0, 0, 0, 255]);
        let a = transition2_into(base.clone(), &from, &to, &mask, 0, 0, 0, 256);
        assert_eq!(&a.rgba[0..4], &[200, 0, 0, 255]);
        let b = transition2_into(base.clone(), &from, &to, &mask, 0, 0, 255, 256);
        assert_eq!(&b.rgba[0..4], &[0, 100, 0, 128]);
    }

   
   
    #[test]
    fn transition2_hard_threshold_uses_mask_blue() {
        let base = solid(2, 1, [0, 0, 0, 0]);
        let from = solid(2, 1, [200, 0, 0, 255]);
        let to = solid(2, 1, [0, 100, 0, 255]);
       
        let mask = Texture {
            width: 2,
            height: 1,
            rgba: vec![0, 0, 0, 255, 0, 0, 255, 255],
        };
        let out = transition2_into(base.clone(), &from, &to, &mask, 0, 0, 128, 256);
        assert_eq!(&out.rgba[0..4], &[0, 100, 0, 255], "mask=0 → source B");
        assert_eq!(&out.rgba[4..8], &[200, 0, 0, 255], "mask=255 → source A");
    }

   
    #[test]
    fn transition2_zero_contrast_is_uniform_blend() {
        let a = [200u8, 0, 0, 255];
        let b = [0u8, 100, 0, 255];
        let table = transition2_weight_table(128, 0);

        assert_eq!(table[0], 129);
        assert_eq!(table[255], 129);
        let out = transition2_pixel(a, b, table[0]);
       
        assert_eq!(out[0], 101);
        assert_eq!(out[1], 50);
    }

   
    #[test]
    fn transition2_pads_narrow_b_and_mask_with_zero() {
        let base = solid(2, 1, [9, 9, 9, 255]);
        let from = solid(3, 1, [100, 110, 120, 255]);
       
        let to = Texture {
            width: 1,
            height: 2,
            rgba: vec![10, 20, 30, 255, 200, 250, 240, 255],
        };
        let mask = Texture {
            width: 1,
            height: 2,
            rgba: vec![0, 0, 255, 255, 0, 0, 255, 255],
        };
       
       
        let out = transition2_into(base, &from, &to, &mask, -1, 0, 255, 0);
        assert_eq!(&out.rgba[0..4], &[0, 0, 0, 0], "out-of-bounds B reads zero; the second row must not be read");
        assert_eq!(&out.rgba[4..8], &[0, 0, 0, 0], "source x=2 is likewise out of bounds");
    }
}

pub fn apply_vertical(texture: &mut Texture) {
    let h = texture.height as usize;
    let w = texture.width as usize;
    if h < 2 || w == 0 {
        return;
    }
    let stride = w * 4;
    for y in 0..(h / 2) {
        let a = y * stride;
        let b = (h - 1 - y) * stride;
        for i in 0..stride {
            texture.rgba.swap(a + i, b + i);
        }
    }
}

#[cfg(test)]
mod flip_tests {
    use super::*;

    fn tex2x2() -> Texture {
       
        Texture {
            width: 2,
            height: 2,
            rgba: vec![
                255, 0, 0, 255,   0, 255, 0, 255,   0, 0, 255, 255,   255, 255, 255, 128,
            ],
        }
    }

   
    #[test]
    fn vertical_swaps_rows_only() {
        let mut t = tex2x2();
        apply_vertical(&mut t);
        assert_eq!(&t.rgba[0..4], &[0, 0, 255, 255], "new row 0 = old row 1, left");
        assert_eq!(&t.rgba[4..8], &[255, 255, 255, 128], "new row 0 = old row 1, right");
        assert_eq!(&t.rgba[8..12], &[255, 0, 0, 255], "new row 1 = old row 0, left");
        assert_eq!(&t.rgba[12..16], &[0, 255, 0, 255], "new row 1 = old row 0, right");
    }

   
    #[test]
    fn horizontal_swaps_columns_only_and_roundtrips() {
        let mut t = tex2x2();
        apply_horizontal(&mut t);
        assert_eq!(&t.rgba[0..4], &[0, 255, 0, 255], "new row 0 left = old row 0 right");
        assert_eq!(&t.rgba[8..12], &[255, 255, 255, 128], "new row 1 left = old row 1 right");
        apply_horizontal(&mut t);
        assert_eq!(t.rgba, tex2x2().rgba, "two horizontal flips must restore");
    }

   
    #[test]
    fn vertical_is_involution() {
        let mut t = tex2x2();
        apply_vertical(&mut t);
        apply_vertical(&mut t);
        assert_eq!(t.rgba, tex2x2().rgba, "two vertical flips must restore");
    }
}

#[cfg(test)]
mod extent_tests {
    use super::*;

    fn tex(w: u32, h: u32) -> Texture {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[(x * 10) as u8, (y * 10) as u8, 7, 255]);
            }
        }
        Texture {
            width: w,
            height: h,
            rgba,
        }
    }

    fn px(t: &Texture, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * t.width + x) * 4) as usize;
        [t.rgba[i], t.rgba[i + 1], t.rgba[i + 2], t.rgba[i + 3]]
    }

   
   
    #[test]
    fn resize_follows_official_geometry() {
        let mut t = tex(10, 10);
       
        apply_resize(&mut t, 5, 2, -3, -1).unwrap();
        assert_eq!((t.width, t.height), (12, 11), "newW=srcW+X+X2");
       
        assert_eq!(px(&t, 0, 0), [0, 0, 0, 0], "the expanded area is transparent");
        assert_eq!(px(&t, 5, 2), [0, 0, 7, 255], "original (0,0) lands at (X,Y)");
        assert_eq!(px(&t, 6, 3), [10, 10, 7, 255], "original (1,1)");
    }

   
    #[test]
    fn resize_negative_margin_crops() {
        let mut t = tex(10, 10);
       
        apply_resize(&mut t, -4, -3, 0, 0).unwrap();
        assert_eq!((t.width, t.height), (6, 7));
       
        assert_eq!(px(&t, 0, 0), [40, 30, 7, 255]);
    }

    #[test]
    fn resize_rejects_non_positive_and_too_large() {
        let mut t = tex(10, 10);
        assert!(apply_resize(&mut t, -20, 0, 0, 0).is_err(), "newW<1 should error");
        assert!(apply_resize(&mut t, 9000, 0, 0, 0).is_err(), "above 0x2000 should error");
    }

   
    #[test]
    fn trim_removes_fully_transparent_edges() {
       
        let mut t = Texture {
            width: 4,
            height: 4,
            rgba: vec![0; 4 * 4 * 4],
        };
        for y in 1..3 {
            for x in 1..3 {
                let i = ((y * 4 + x) * 4) as usize;
                t.rgba[i] = 9;
                t.rgba[i + 3] = 255;
            }
        }
        apply_trim(&mut t, 15);
        assert_eq!((t.width, t.height), (2, 2));
        assert_eq!(px(&t, 0, 0), [9, 0, 0, 255]);
    }

   
    #[test]
    fn trim_honours_direction_mask() {
        let mut t = Texture {
            width: 2,
            height: 3,
            rgba: vec![0; 2 * 3 * 4],
        };
       
        for y in 1..3 {
            for x in 0..2 {
                let i = ((y * 2 + x) * 4) as usize;
                t.rgba[i + 3] = 255;
            }
        }
        apply_trim(&mut t, 8);
        assert_eq!(t.height, 2, "crops the top edge only");
        assert_eq!(t.width, 2, "width unchanged");
    }

   
   
    #[test]
    fn trim_zero_mask_is_noop() {
        let mut t = Texture {
            width: 4,
            height: 4,
            rgba: vec![0; 4 * 4 * 4],
        };
        for y in 1..3 {
            for x in 1..3 {
                let i = ((y * 4 + x) * 4) as usize;
                t.rgba[i] = 9;
                t.rgba[i + 3] = 255;
            }
        }
        let before = t.rgba.clone();
        apply_trim(&mut t, 0);
        assert_eq!((t.width, t.height), (4, 4));
        assert_eq!(t.rgba, before);
    }

   
    #[test]
    fn meido_scales_channels_by_half_byte_ratio() {
        let mut t = Texture {
            width: 1,
            height: 1,
            rgba: vec![100, 100, 100, 255],
        };
        apply_meido(&mut t, 0x00ff_ff00);
       
        assert_eq!(px(&t, 0, 0), [199, 199, 0, 255], "blue gain 0 ⇒ 0");
    }

   
    #[test]
    fn meido_default_gain_is_identity() {
        let mut t = tex(2, 2);
        let before = t.rgba.clone();
        apply_meido(&mut t, 0x0080_8080);
        assert_eq!(t.rgba, before);
    }
}
