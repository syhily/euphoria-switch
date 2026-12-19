use crate::soft::imageop::transition_rect;
use crate::soft::texture::Texture;

#[derive(Clone, Copy, Debug)]
pub struct Transition2Params {
    pub dx: i64,
    pub dy: i64,
    pub set: i64,
    pub set2: i64,
}

pub fn transition2_into(
    base: Texture,
    from: &Texture,
    to: &Texture,
    mask: &Texture,
    params: Transition2Params,
) -> Texture {
    transition2_into_images(
        base,
        crate::soft::render::ImageRef::from_texture(from),
        crate::soft::render::ImageRef::from_texture(to),
        crate::soft::render::ImageRef::from_texture(mask),
        params,
    )
}

pub(crate) fn transition2_into_images(
    base: Texture,
    from: crate::soft::render::ImageRef<'_>,
    to: crate::soft::render::ImageRef<'_>,
    mask: crate::soft::render::ImageRef<'_>,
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
    let from_stride = from.width as usize * 4;
    let to_stride = to.width as usize * 4;
    let mask_stride = mask.width as usize * 4;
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
