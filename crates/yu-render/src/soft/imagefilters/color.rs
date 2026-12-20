use crate::core::Texture;
use crate::soft::imagefilters::luma;

pub fn apply_rotation(texture: &mut Texture, degrees: i64) {
    *texture = yu_gfx::surface::rotation::rotated(texture, degrees);
}

pub fn apply_saido(texture: &mut Texture, sat: i64) {
    let set = sat as i32;
    for px in texture.rgba.chunks_exact_mut(4) {
        let l = (i32::from(px[0]) + i32::from(px[1]) + i32::from(px[2])) / 3;
        if set < 0x80 {
            let k = 0x80 - set;
            for channel in px.iter_mut().take(3) {
                let d = l - i32::from(*channel);
                *channel = (i32::from(*channel) + ((d * k) >> 7)) as u8;
            }
        } else {
            let k0 = set - 0x80;
            let ch = [0usize, 1, 2];
            let p = [i32::from(px[0]), i32::from(px[1]), i32::from(px[2])];
            let d = [p[0] - l, p[1] - l, p[2] - l];
            let trial = [
                p[0] + ((d[0] * k0) >> 7),
                p[1] + ((d[1] * k0) >> 7),
                p[2] + ((d[2] * k0) >> 7),
            ];
            let mut k = k0;

            for &c in &ch {
                if trial[c] > 0xff && d[c] != 0 {
                    k = k.min((0xff - p[c]) * 0x80 / d[c]);
                }
                if trial[c] < 0 && d[c] != 0 {
                    k = k.min(p[c] * -0x80 / d[c]);
                }
            }
            for &c in &ch {
                px[c] = (p[c] + ((d[c] * k) >> 7)) as u8;
            }
        }
    }
}

pub fn apply_akarusa(texture: &mut Texture, value: i64) {
    let off = (value as i32) - 0x80;
    for px in texture.rgba.chunks_exact_mut(4) {
        for channel in px.iter_mut().take(3) {
            *channel = (i32::from(*channel) + off).clamp(0, 255) as u8;
        }
    }
}

pub fn apply_mono(texture: &mut Texture, threshold: i64) {
    let t = threshold.clamp(0, 255) as u32;
    for px in texture.rgba.chunks_exact_mut(4) {
        let v = if luma(px) >= t { 255u8 } else { 0u8 };
        px[0] = v;
        px[1] = v;
        px[2] = v;
    }
}

pub fn apply_mosaic(texture: &mut Texture, block: i64) {
    let n = block.max(1) as u32;
    if n <= 1 {
        return;
    }
    let (w, h) = (texture.width, texture.height);
    let src = std::mem::take(&mut texture.rgba);
    let mut out = vec![0u8; src.len()];
    for by in (0..h).step_by(n as usize) {
        for bx in (0..w).step_by(n as usize) {
            let si = ((by * w + bx) * 4) as usize;
            let p = [src[si], src[si + 1], src[si + 2], src[si + 3]];
            for y in by..(by + n).min(h) {
                for x in bx..(bx + n).min(w) {
                    let di = ((y * w + x) * 4) as usize;
                    out[di..di + 4].copy_from_slice(&p);
                }
            }
        }
    }
    texture.rgba = out;
}
