use crate::matrix::Rect;

pub(super) fn fixture(w: usize, h: usize, seed: u64, index: usize) -> Vec<u8> {
    let salt = (seed as u8).wrapping_add(index as u8 * 53);
    (0..w * h)
        .flat_map(|i| {
            let n = i as u8;
            [
                n.wrapping_mul(31) ^ salt,
                n.wrapping_mul(17) ^ 0xb5,
                n.wrapping_mul(77) ^ 0x38,
                n.wrapping_mul(13),
            ]
        })
        .collect()
}

pub(super) fn bitmap_fixture(rgb: u32) -> [[u8; 4]; 4] {
    let [_, r, g, b] = rgb.to_be_bytes();
    [[r, g, b, 255], [b, r, g, 0], [g, b, r, 128], [!r, !g, !b, 255]]
}

pub(super) fn decoded_bitmap_fixture(rgb: u32) -> [[u8; 4]; 4] {
    let mut pixels = bitmap_fixture(rgb);
    for pixel in &mut pixels {
        if pixel[3] == 0 {
            pixel[..3].copy_from_slice(&[128; 3]);
        }
    }
    pixels
}

pub(super) fn clamp_region([x, y, x2, y2]: Rect, w: usize, h: usize) -> Rect {
    let max_x = w as i64 - 1;
    let max_y = h as i64 - 1;
    [
        x.clamp(0, max_x),
        y.clamp(0, max_y),
        x2.clamp(0, max_x),
        y2.clamp(0, max_y),
    ]
}

pub(super) fn reference_tint(pixels: &mut [u8], gain: u32) {
    for pixel in pixels.chunks_exact_mut(4) {
        for (c, ch) in pixel.iter_mut().take(3).enumerate() {
            let v = ((gain >> (16 - 8 * c)) & 255) as i32;
            let x = i32::from(*ch);
            let hi = (v - 128).max(0);
            let lo = (128 - v).max(0);
            let delta = (((255 - x) * hi) >> 7) - ((x * lo) >> 7);
            *ch = ((x + delta) & 0xff) as u8;
        }
    }
}

pub(super) fn reference_size4(
    input: &[u8],
    (w, h): (usize, usize),
    (dw, dh): (usize, usize),
    region: Option<Rect>,
) -> Option<Vec<u8>> {
    if dw > w {
        return None;
    }
    let ratio = w / dw;
    let [left, top, _, _] = region.unwrap_or([0, 0, w as i64 - 1, h as i64 - 1]);
    let texel = |x: i64, y: i64| -> [u8; 4] {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return [0; 4];
        }
        let at = (y as usize * w + x as usize) * 4;
        [input[at], input[at + 1], input[at + 2], input[at + 3]]
    };
    let mut out = Vec::with_capacity(dw * dh * 4);
    for y in 0..dh {
        for x in 0..dw {
            let (sx, sy) = (left + x as i64 * ratio as i64, top + y as i64 * ratio as i64);
            let mut pixel = [0; 4];
            if ratio == 1 {
                pixel = texel(sx, sy);
            } else if ratio == 2 {
                let a = texel(sx, sy);
                let b = texel(sx, sy + 1);
                let c = texel(sx + 1, sy);
                let d = texel(sx + 1, sy + 1);
                for channel in 0..4 {
                    let left = (u32::from(a[channel]) + u32::from(b[channel])).div_ceil(2);
                    let right = (u32::from(c[channel]) + u32::from(d[channel])).div_ceil(2);
                    pixel[channel] = (left + right).div_ceil(2) as u8;
                }
            } else {
                for channel in 0..4 {
                    let mut sum = 0i16;
                    for row in 0..ratio {
                        for column in 0..ratio {
                            let p = texel(sx + column as i64, sy + row as i64);
                            sum = sum.wrapping_add(i16::from(p[channel]));
                        }
                    }
                    pixel[channel] = (sum as i32 / (ratio * ratio) as i32) as u8;
                }
            }
            out.extend_from_slice(&pixel);
        }
    }
    Some(out)
}

pub(super) fn reference_scale(
    input: &[u8],
    (w, h): (usize, usize),
    (dw, dh): (usize, usize),
    linear: bool,
    region: Option<Rect>,
) -> Vec<u8> {
    let [x, y, x2, y2] = region.unwrap_or([0, 0, w as i64 - 1, h as i64 - 1]);
    if linear {
        let axis = |start: i64, end: i64, dst: usize, pos: usize| {
            let rx = (end - start) * 100;
            let output = dst as i64 * 100;
            let den = if output == 100 { 100 } else { output - 100 };
            let fraction = (start * 100 % 100) * 256 / 100;
            let (a, b) = if output < rx { (fraction, 0) } else { (0, fraction) };
            let mapped = rx * (pos as i64 * 256 + a) / den + b;
            (start + (mapped >> 8), mapped & 255)
        };
        let texel = |x: i64, y: i64| -> [u64; 4] {
            if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
                return [0; 4];
            }
            let at = (y as usize * w + x as usize) * 4;
            std::array::from_fn(|c| u64::from(input[at + c]))
        };
        let mut out = Vec::with_capacity(dw * dh * 4);
        for dy in 0..dh {
            let (iy, fy) = axis(y, y2, dh, dy);
            for dx in 0..dw {
                let (ix, fx) = axis(x, x2, dw, dx);
                let a = texel(ix, iy);
                let b = texel(ix + 1, iy);
                let c = texel(ix, iy + 1);
                let d = texel(ix + 1, iy + 1);
                for channel in 0..4 {
                    let top = a[channel] * u64::from(256 - fx as u32) + b[channel] * u64::from(fx as u32);
                    let bottom = c[channel] * u64::from(256 - fx as u32) + d[channel] * u64::from(fx as u32);
                    out.push((top * u64::from(256 - fy as u32) / 65536 + bottom * u64::from(fy as u32) / 65536) as u8);
                }
            }
        }
        return out;
    }
    let step_x = (((x2 - x + 1).max(1)) << 16) / dw as i64;
    let step_y = (((y2 - y + 1).max(1)) << 16) / dh as i64;
    let texel = |x: i64, y: i64| -> [u8; 4] {
        if x < 0 || y < 0 || x >= w as i64 || y >= h as i64 {
            return [0; 4];
        }
        let at = (y as usize * w + x as usize) * 4;
        [input[at], input[at + 1], input[at + 2], input[at + 3]]
    };
    let mut out = Vec::with_capacity(dw * dh * 4);
    for dy in 0..dh {
        let sy = y + ((dy as i64 * step_y) >> 16);
        for dx in 0..dw {
            let sx = x + ((dx as i64 * step_x) >> 16);
            out.extend_from_slice(&texel(sx, sy));
        }
    }
    out
}

#[derive(Clone, Copy, Debug)]
pub(super) struct PanelChild {
    pub(super) x: i64,
    pub(super) y: i64,
    pub(super) z: i64,
    pub(super) nested: bool,
    pub(super) alpha_aware: bool,
    pub(super) visible: bool,
    pub(super) size: (usize, usize),
    pub(super) pixels: Option<[[u8; 4]; 4]>,
}
