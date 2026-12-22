use crate::SizeU32;
use crate::surface::RgbaView;
use crate::surface::Texture;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScaleProfile {
    #[default]
    Modern,
    Legacy,
}

pub fn axis(start: i64, end: i64, output: u32, index: u32) -> (i64, i64) {
    let rx = end - start;
    let dw = i64::from(output) * 100;
    let den = if dw == 100 { 100 } else { dw - 100 };
    let fraction = (start % 100) * 256 / 100;
    let (a, b) = if dw < rx { (fraction, 0) } else { (0, fraction) };
    let mapped = rx * (i64::from(index) * 256 + a) / den + b;
    (start / 100 + (mapped >> 8), mapped & 255)
}

#[inline]
fn row(src: &impl RgbaView, y: i64) -> Option<&[u8]> {
    let (width, height, rgba) = (src.rgba_width(), src.rgba_height(), src.rgba_bytes());
    if y < 0 || y >= i64::from(height) {
        return None;
    }
    let start = y as usize * width as usize * 4;
    Some(&rgba[start..start + width as usize * 4])
}

#[inline]
fn in_row(row: Option<&[u8]>, x: i64) -> [u8; 4] {
    match row {
        Some(bytes) if x >= 0 && (x as usize) < bytes.len() / 4 => {
            let at = x as usize * 4;
            [bytes[at], bytes[at + 1], bytes[at + 2], bytes[at + 3]]
        }
        _ => [0; 4],
    }
}

pub fn texel(src: &impl RgbaView, x: i64, y: i64) -> [u8; 4] {
    let (width, height, rgba) = (src.rgba_width(), src.rgba_height(), src.rgba_bytes());
    if x < 0 || y < 0 || x >= i64::from(width) || y >= i64::from(height) {
        return [0; 4];
    }
    let at = (y as usize * width as usize + x as usize) * 4;
    [rgba[at], rgba[at + 1], rgba[at + 2], rgba[at + 3]]
}

pub fn nearest(src: &impl RgbaView, size: SizeU32, region: [i64; 4]) -> Vec<u8> {
    let [left, top, right, bottom] = region;
    let width = (right - left + 1).max(1);
    let height = (bottom - top + 1).max(1);
    let step_x = (width << 16) / i64::from(size.width);
    let step_y = (height << 16) / i64::from(size.height);
    let stride = size.width as usize * 4;
    let mut out = vec![0u8; stride * size.height as usize];
    if stride == 0 || size.height == 0 {
        return out;
    }
    let src_w = i64::from(src.rgba_width());
    let src_h = i64::from(src.rgba_height());
    let src_bytes = src.rgba_bytes();
    let src_stride = src_w as usize * 4;
    let x_offsets: Vec<usize> = (0..size.width)
        .map(|x| {
            let sx = left + ((i64::from(x) * step_x) >> 16);
            if sx >= 0 && sx < src_w {
                (sx as usize) * 4
            } else {
                usize::MAX
            }
        })
        .collect();
    let mut prev_sy: Option<i64> = None;
    for y in 0..size.height as usize {
        let sy = top + ((y as i64 * step_y) >> 16);
        if prev_sy == Some(sy) && y > 0 {
            let (done, cur) = out.split_at_mut(y * stride);
            cur[..stride].copy_from_slice(&done[(y - 1) * stride..y * stride]);
            continue;
        }
        prev_sy = Some(sy);
        let line = &mut out[y * stride..(y + 1) * stride];
        if sy >= 0 && sy < src_h {
            let sbase = sy as usize * src_stride;
            for (pixel, &off) in line.as_chunks_mut::<4>().0.iter_mut().zip(&x_offsets) {
                if off != usize::MAX {
                    pixel.copy_from_slice(&src_bytes[sbase + off..sbase + off + 4]);
                } else {
                    pixel.copy_from_slice(&[0; 4]);
                }
            }
        } else {
            line.fill(0);
        }
    }
    out
}

pub fn bilinear_pixel(
    p00: [u8; 4],
    p01: [u8; 4],
    p10: [u8; 4],
    p11: [u8; 4],
    fx: u32,
    fy: u32,
    profile: ScaleProfile,
) -> [u8; 4] {
    if fx == 0 && fy == 0 {
        return p00;
    }
    if p00 == [0; 4] && p01 == [0; 4] && p10 == [0; 4] && p11 == [0; 4] {
        return [0; 4];
    }
    std::array::from_fn(|c| {
        let top = u64::from(p00[c]) * u64::from(256 - fx) + u64::from(p01[c]) * u64::from(fx);
        let bottom = u64::from(p10[c]) * u64::from(256 - fx) + u64::from(p11[c]) * u64::from(fx);
        let value = match profile {
            ScaleProfile::Modern => top * u64::from(256 - fy) / 65536 + bottom * u64::from(fy) / 65536,
            ScaleProfile::Legacy => {
                let h0 = top / 256;
                let h1 = bottom / 256;
                (h0 * u64::from(256 - fy) + h1 * u64::from(fy)) / 256
            }
        };
        value as u8
    })
}

pub fn bilinear(src: &impl RgbaView, size: SizeU32, region: [i64; 4], profile: ScaleProfile) -> Vec<u8> {
    let [left, top, right, bottom] = region.map(|v| v * 100);
    bilinear_hundredths(src, size, [left, top, right, bottom], profile)
}

pub fn bilinear_hundredths(src: &impl RgbaView, size: SizeU32, region: [i64; 4], profile: ScaleProfile) -> Vec<u8> {
    let [left, top, right, bottom] = region;
    let mut out = vec![0u8; size.width as usize * size.height as usize * 4];
    let stride = size.width as usize * 4;
    if stride == 0 {
        return out;
    }
    let xs: Vec<(i64, u32)> = (0..size.width)
        .map(|x| {
            let (ix, fx) = axis(left, right, size.width, x);
            (ix, fx as u32)
        })
        .collect();
    for (y, line) in out.chunks_exact_mut(stride).enumerate() {
        let (iy, fy) = axis(top, bottom, size.height, y as u32);
        let upper = row(src, iy);
        let lower = row(src, iy + 1);
        if upper.is_none() && lower.is_none() {
            continue;
        }
        for (pixel, &(ix, fx)) in line.as_chunks_mut::<4>().0.iter_mut().zip(&xs) {
            pixel.copy_from_slice(&bilinear_pixel(
                in_row(upper, ix),
                in_row(upper, ix + 1),
                in_row(lower, ix),
                in_row(lower, ix + 1),
                fx,
                fy as u32,
                profile,
            ));
        }
    }
    out
}

pub fn size4_supersample(src: &Texture, size: SizeU32, region: [i64; 4]) -> Option<Vec<u8>> {
    let [left, top, right, bottom] = region;
    let region_w = right - left + 1;
    let region_h = bottom - top + 1;
    if i64::from(size.width) > region_w || i64::from(size.height) > region_h {
        return None;
    }
    let map = |k: u32, out: u32, span: i64| -> i64 { ((i64::from(k) * 65536 / i64::from(2 * out)) * span) >> 8 };
    let maps = |axis: &mut Vec<i64>, out: u32, span: i64| {
        axis.clear();
        for k in 0..2 * out {
            axis.push(map(k, out, span));
        }
    };
    let mut xs = Vec::new();
    let mut ys = Vec::new();
    maps(&mut xs, size.width, region_w);
    maps(&mut ys, size.height, region_h);
    let mut out = vec![0u8; size.width as usize * size.height as usize * 4];
    let stride = size.width as usize * 4;
    if stride == 0 || size.width < 2 || size.height < 2 {
        return Some(out);
    }
    let sample = |x: i64, y: i64| -> [i32; 4] {
        let (ix, fx) = (left + (x >> 8), (x & 255) as i32);
        let (iy, fy) = (top + (y >> 8), (y & 255) as i32);
        let p = |px: i64, py: i64| -> [i32; 4] {
            let t = texel(src, px, py);
            [i32::from(t[0]), i32::from(t[1]), i32::from(t[2]), i32::from(t[3])]
        };
        let p00 = p(ix, iy);
        let p01 = p(ix + 1, iy);
        let p10 = p(ix, iy + 1);
        let p11 = p(ix + 1, iy + 1);
        std::array::from_fn(|c| {
            let h0 = p00[c] + (((p01[c] - p00[c]) * fx) >> 8);
            let h1 = p10[c] + (((p11[c] - p10[c]) * fx) >> 8);
            (h0 + (((h1 - h0) * fy) >> 8)) & 255
        })
    };
    for y in 0..size.height - 2 {
        let line = &mut out[y as usize * stride..][..stride];
        for x in 0..size.width - 1 {
            let s00 = sample(xs[(2 * x) as usize], ys[(2 * y) as usize]);
            let s01 = sample(xs[(2 * x + 1) as usize], ys[(2 * y) as usize]);
            let s10 = sample(xs[(2 * x) as usize], ys[(2 * y + 1) as usize]);
            let s11 = sample(xs[(2 * x + 1) as usize], ys[(2 * y + 1) as usize]);
            let pixel = &mut line[x as usize * 4..][..4];
            for c in 0..4 {
                pixel[c] = ((s00[c] + s01[c] + s10[c] + s11[c]) >> 2) as u8;
            }
        }
    }
    Some(out)
}

pub fn average(pair: (u32, u32)) -> u32 {
    (pair.0 + pair.1).div_ceil(2)
}

pub fn size4(src: &impl RgbaView, size: SizeU32, region: [i64; 4], profile: ScaleProfile) -> Option<Vec<u8>> {
    let src_w = src.rgba_width();
    let src_h = src.rgba_height();
    let src_bytes = src.rgba_bytes();
    let ratio = src_w / size.width;
    if ratio == 0 {
        return None;
    }
    let ratio = ratio as usize;
    let [left, top, _, _] = region;
    let mut out = vec![0u8; size.width as usize * size.height as usize * 4];
    let stride = size.width as usize * 4;
    if stride == 0 {
        return Some(out);
    }
    if ratio == 2 && profile == ScaleProfile::Modern {
        let full_row_bytes = src_w as usize * 4;
        for (y, line) in out.chunks_exact_mut(stride).enumerate() {
            let sy = top + (y as i64) * 2;
            if sy >= 0 && sy + 1 < i64::from(src_h) {
                let r0 = sy as usize * full_row_bytes;
                let r1 = (sy + 1) as usize * full_row_bytes;
                let row0 = &src_bytes[r0..r0 + full_row_bytes];
                let row1 = &src_bytes[r1..r1 + full_row_bytes];
                if left >= 0 && left + (size.width as i64) * 2 <= i64::from(src_w) {
                    let start = left as usize * 4;
                    let p0 = &row0[start..];
                    let p1 = &row1[start..];
                    for ((dst, pair0), pair1) in line
                        .as_chunks_mut::<4>()
                        .0
                        .iter_mut()
                        .zip(p0.as_chunks::<8>().0.iter())
                        .zip(p1.as_chunks::<8>().0.iter())
                    {
                        for c in 0..4 {
                            let a0 = u32::from(pair0[c]) + u32::from(pair1[c]) + 1;
                            let a1 = u32::from(pair0[4 + c]) + u32::from(pair1[4 + c]) + 1;
                            let lo = a0 >> 1;
                            let hi = a1 >> 1;
                            dst[c] = ((lo + hi + 1) >> 1) as u8;
                        }
                    }
                    continue;
                }
            }
            for (x, pixel) in line.as_chunks_mut::<4>().0.iter_mut().enumerate() {
                let sx = left + (x as i64) * 2;
                let p00 = sample_texel(src_bytes, src_w, src_h, sx, sy);
                let p10 = sample_texel(src_bytes, src_w, src_h, sx, sy + 1);
                let p01 = sample_texel(src_bytes, src_w, src_h, sx + 1, sy);
                let p11 = sample_texel(src_bytes, src_w, src_h, sx + 1, sy + 1);
                for c in 0..4 {
                    let a0 = u32::from(p00[c]) + u32::from(p10[c]) + 1;
                    let a1 = u32::from(p01[c]) + u32::from(p11[c]) + 1;
                    pixel[c] = (((a0 >> 1) + (a1 >> 1) + 1) >> 1) as u8;
                }
            }
        }
        return Some(out);
    }
    let xs: Vec<i64> = (0..size.width).map(|x| left + (x as i64) * ratio as i64).collect();
    for (y, line) in out.chunks_exact_mut(stride).enumerate() {
        let sy = top + (y as i64) * ratio as i64;
        let upper = if sy >= 0 && sy < i64::from(src_h) {
            let s = sy as usize * src_w as usize * 4;
            Some(&src_bytes[s..s + src_w as usize * 4])
        } else {
            None
        };
        if ratio == 1 {
            for (pixel, &sx) in line.as_chunks_mut::<4>().0.iter_mut().zip(&xs) {
                pixel.copy_from_slice(&in_row(upper, sx));
            }
            continue;
        }
        for (pixel, &sx) in line.as_chunks_mut::<4>().0.iter_mut().zip(&xs) {
            let count = (ratio * ratio) as i32;
            let mut sums = [0i16; 4];
            for r in 0..ratio {
                let ry = sy + r as i64;
                if ry < 0 || ry >= i64::from(src_h) {
                    continue;
                }
                let base = ry as usize * src_w as usize * 4;
                for column in 0..ratio {
                    let cx = sx + column as i64;
                    if cx < 0 || cx >= i64::from(src_w) {
                        continue;
                    }
                    let off = base + cx as usize * 4;
                    for c in 0..4 {
                        sums[c] = sums[c].wrapping_add(i16::from(src_bytes[off + c]));
                    }
                }
            }
            for c in 0..4 {
                pixel[c] = (sums[c] as i32 / count) as u8;
            }
        }
    }
    Some(out)
}

#[inline]
fn sample_texel(bytes: &[u8], width: u32, height: u32, x: i64, y: i64) -> [u8; 4] {
    if x < 0 || y < 0 || x >= i64::from(width) || y >= i64::from(height) {
        return [0; 4];
    }
    let off = (y as usize * width as usize + x as usize) * 4;
    [bytes[off], bytes[off + 1], bytes[off + 2], bytes[off + 3]]
}
