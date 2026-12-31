use crate::surface::RgbaView;
use crate::surface::Texture;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Transition2Params {
    pub dx: i64,

    pub dy: i64,

    pub set: i64,

    pub set2: i64,
}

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

pub fn blend_transition(from: &Texture, to: &Texture, blend: i64, size: Option<(u32, u32)>) -> Texture {
    blend_transition_images(from, to, blend, size)
}

#[inline(always)]
fn mix_low(from: i32, to: i32, weight: i32) -> i32 {
    from + (((to - from) * weight) >> 8)
}

#[inline(always)]
fn mix_mid(from: i32, to: i32) -> i32 {
    (from + to + 1) >> 1
}

#[inline(always)]
fn mix_high(from: i32, to: i32, weight: i32) -> i32 {
    to + (((from - to) * weight) >> 8)
}

fn blend_rows(
    out: &mut [u8],
    from: &impl RgbaView,
    to: &impl RgbaView,
    ww: usize,
    h: usize,
    mut mix: impl FnMut(i32, i32) -> i32,
) {
    let fw = from.rgba_width() as usize;
    let fh = from.rgba_height() as usize;
    let overlap = fw.min(ww);
    for y in 0..h {
        let Some(to_row) = to.rgba_bytes().get(y * ww * 4..(y + 1) * ww * 4) else {
            break;
        };
        let from_row = if y < fh {
            from.rgba_bytes().get(y * fw * 4..y * fw * 4 + overlap * 4)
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
        let from_bytes = from_row.unwrap_or(&[]);
        for (i, dst) in out_row.chunks_exact_mut(4).enumerate() {
            let x = (x0 + i) * 4;
            let in_from = x + 4 <= from_bytes.len();
            for c in 0..4 {
                let from_value = if in_from { i32::from(from_bytes[x + c]) } else { 0 };
                dst[c] = mix(from_value, i32::from(to_row[x + c])).clamp(0, 255) as u8;
            }
        }
    }
}

pub fn blend_transition_images(
    from: &impl RgbaView,
    to: &impl RgbaView,
    blend: i64,
    size: Option<(u32, u32)>,
) -> Texture {
    let f = (blend.clamp(0, 255) as u32) + 1;
    let (w, h) = match size {
        Some(size) => size,
        None => (to.rgba_width(), to.rgba_height()),
    };
    if w == 0 || h == 0 {
        return Texture {
            width: w,
            height: h,
            rgba: Vec::new(),
        };
    }
    let ww = w as usize;
    let mut out = vec![0u8; ww * (h as usize) * 4];
    if f < 128 {
        blend_rows(&mut out, from, to, ww, h as usize, |a, b| mix_low(a, b, f as i32));
    } else if f == 128 {
        blend_rows(&mut out, from, to, ww, h as usize, mix_mid);
    } else {
        blend_rows(&mut out, from, to, ww, h as usize, |a, b| {
            mix_high(a, b, 256 - f as i32)
        });
    }
    if ww % 2 == 1 {
        let x = ww - 1;
        let fw = from.rgba_width() as usize;
        for y in 0..h as usize {
            let (Some(to_row), Some(out_row)) = (
                to.rgba_bytes().get(y * ww * 4..(y + 1) * ww * 4),
                out.get_mut(y * ww * 4..(y + 1) * ww * 4),
            ) else {
                break;
            };
            let from_row = from.rgba_bytes().get(y * fw * 4..(y + 1) * fw * 4);
            let px_from = match from_row {
                Some(row) if x * 4 + 4 <= row.len() => [row[x * 4], row[x * 4 + 1], row[x * 4 + 2], row[x * 4 + 3]],
                _ => [0; 4],
            };
            let px_to = [to_row[x * 4], to_row[x * 4 + 1], to_row[x * 4 + 2], to_row[x * 4 + 3]];
            out_row[x * 4..x * 4 + 4].copy_from_slice(&transition_pixel(px_from, px_to, f, true));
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
    from: &impl RgbaView,
    to: &impl RgbaView,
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
    let (tw, th) = (to.rgba_width() as i64, to.rgba_height() as i64);
    let out_stride = out.width as usize * 4;
    let from_stride = from.rgba_width() as usize * 4;
    let to_stride = to.rgba_width() as usize * 4;
    for ty in y_start..y_end {
        let sy = (ty - dy) as usize;
        let fx0 = ux0;
        let from_row = &from.rgba_bytes()[sy * from_stride + fx0 * 4..][..(x_end - x_start) as usize * 4];
        for i in 0..(x_end - x_start) as usize {
            let sx = fx0 as i64 + i as i64;
            let mut px_to = [0u8; 4];
            if sx < tw && (sy as i64) < th {
                let ti = sy * to_stride + (sx as usize) * 4;
                px_to.copy_from_slice(&to.rgba_bytes()[ti..ti + 4]);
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

pub fn transition2_into(
    base: Texture,
    from: &impl RgbaView,
    to: &impl RgbaView,
    mask: &impl RgbaView,
    params: Transition2Params,
) -> Texture {
    let Transition2Params { dx, dy, set, set2 } = params;
    let dx = dx.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let dy = dy.clamp(i64::from(i32::MIN), i64::from(i32::MAX));
    let mut out = base;
    let (x_start, y_start, x_end, y_end, ux0, _uy0) = transition_rect(&out, from, dx, dy);
    if x_start >= x_end || y_start >= y_end {
        return out;
    }

    let f = 256i32.wrapping_sub((set as i32).min(255));
    let copy_from = f == 256;
    let copy_to = f <= 1;
    let table = if copy_from || copy_to {
        [0i32; 256]
    } else {
        transition2_weight_table(f, set2 as i32)
    };
    let out_stride = out.width as usize * 4;
    let from_stride = from.rgba_width() as usize * 4;
    let to_stride = to.rgba_width() as usize * 4;
    let mask_stride = mask.rgba_width() as usize * 4;
    for ty in y_start..y_end {
        let sy = (ty - dy) as usize;
        let w = (x_end - x_start) as usize;
        let frow = &from.rgba_bytes()[sy * from_stride + ux0 * 4..][..w * 4];

        let trow = if sy < to.rgba_height() as usize && ux0 < to.rgba_width() as usize {
            let start = sy * to_stride + ux0 * 4;
            let avail = (to.rgba_width() as usize - ux0) * 4;
            Some(&to.rgba_bytes()[start..start + avail.min(w * 4)])
        } else {
            None
        };
        let mrow = if sy < mask.rgba_height() as usize && ux0 < mask.rgba_width() as usize {
            let start = sy * mask_stride + ux0 * 4;
            let avail = (mask.rgba_width() as usize - ux0) * 4;
            Some(&mask.rgba_bytes()[start..start + avail.min(w * 4)])
        } else {
            None
        };
        for i in 0..w {
            let fi = i * 4;
            let mut px_a = [0u8; 4];
            px_a.copy_from_slice(&frow[fi..fi + 4]);
            let mut px_b = [0u8; 4];
            if let Some(row) = trow
                && fi + 4 <= row.len()
            {
                px_b.copy_from_slice(&row[fi..fi + 4]);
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

pub fn transition_rect(base: &Texture, from: &impl RgbaView, dx: i64, dy: i64) -> (i64, i64, i64, i64, usize, usize) {
    let x_start = dx.max(0);
    let y_start = dy.max(0);
    let x_end = dx
        .saturating_add(i64::from(from.rgba_width()))
        .min(i64::from(base.width));
    let y_end = dy
        .saturating_add(i64::from(from.rgba_height()))
        .min(i64::from(base.height));
    let ux0 = (x_start - dx) as usize;
    let uy0 = (y_start - dy) as usize;
    (x_start, y_start, x_end.max(x_start), y_end.max(y_start), ux0, uy0)
}

pub fn transition2_weight_table(f: i32, set2: i32) -> [i32; 256] {
    let mut table = [0i32; 256];
    if set2 == 256 {
        let set = 256i32.wrapping_sub(f);
        for (j, w) in table.iter_mut().enumerate() {
            *w = if (j as i32) < set { 0 } else { 256 };
        }
        return table;
    }
    let base = (set2 >> 1).wrapping_mul(f).wrapping_sub(set2 << 7).wrapping_add(f);
    let mut acc = 0i32;
    for w in table.iter_mut() {
        let v = (acc >> 1).wrapping_add(base);
        *w = if v > 255 { 256 } else { v.wrapping_add(1) };
        acc = acc.wrapping_add(set2);
    }
    table
}

pub fn transition2_pixel(a: [u8; 4], b: [u8; 4], w: i32) -> [u8; 4] {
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
