use crate::core::Texture;

fn msvc_rand(seed: &mut u32) -> u32 {
    *seed = seed.wrapping_mul(0x34_3fd).wrapping_add(0x26_9ec3);
    (*seed >> 16) & 0x7fff
}

const DIFFUSION_PERM: [[u8; 4]; 24] = [
    [3, 2, 1, 0],
    [2, 3, 1, 0],
    [3, 1, 2, 0],
    [1, 3, 2, 0],
    [2, 1, 3, 0],
    [1, 2, 3, 0],
    [3, 2, 0, 1],
    [2, 3, 0, 1],
    [3, 0, 2, 1],
    [0, 3, 2, 1],
    [2, 0, 3, 1],
    [0, 2, 3, 1],
    [3, 1, 0, 2],
    [1, 3, 0, 2],
    [3, 0, 1, 2],
    [0, 3, 1, 2],
    [1, 0, 3, 2],
    [0, 1, 3, 2],
    [2, 1, 0, 3],
    [1, 2, 0, 3],
    [2, 0, 1, 3],
    [0, 2, 1, 3],
    [1, 0, 2, 3],
    [0, 1, 2, 3],
];

fn permute_block(rgba: &mut [u8], width: usize, x: usize, y: usize, seed: &mut u32) {
    let perm = DIFFUSION_PERM[(msvc_rand(seed) % 24) as usize];
    let base = (y * width + x) * 4;
    let next_row = base + width * 4;

    let px = |i: usize| -> [u8; 3] { [rgba[i], rgba[i + 1], rgba[i + 2]] };
    let src = [px(base), px(base + 4), px(next_row), px(next_row + 4)];
    let dst = [base, base + 4, next_row, next_row + 4];
    for (k, at) in dst.iter().enumerate() {
        let from = src[perm[k] as usize];
        rgba[*at] = from[0];
        rgba[*at + 1] = from[1];
        rgba[*at + 2] = from[2];
    }
}

pub fn apply_diffusion(texture: &mut Texture, strength: i64, seed: &mut u32) {
    let width = texture.width as usize;
    let height = texture.height as usize;
    if width < 2 || height < 2 {
        return;
    }
    let passes = strength / 2;
    if passes <= 0 {
        return;
    }
    let (x0, y0) = (0i64, 0i64);
    let (x1, y1) = (width as i64 - 1, height as i64 - 1);
    let rgba = &mut texture.rgba;
    for it in 0..passes {
        let mut y = y0;
        while y < y1 {
            let mut x = x0 + it;
            while x < x1 {
                permute_block(rgba, width, x as usize, y as usize, seed);
                x += 2;
            }
            y += 2;
        }

        let mut y = y1 - 1;
        while y >= y0 {
            let mut x = x1 - 1 - it;
            let mut counter = x0 + it;
            while counter < x1 {
                permute_block(rgba, width, x as usize, y as usize, seed);
                x -= 2;
                counter += 2;
            }
            y -= 2;
        }
    }
}

pub fn apply_whirlpool(texture: &mut Texture, progress: i64) {
    let width = texture.width as i64;
    let height = texture.height as i64;
    if width == 0 || height == 0 {
        return;
    }
    let cx = width / 2;
    let cy = height / 2;
    let maxr = whirlpool_maxr(width, height);
    if maxr <= 0 {
        return;
    }

    const DEG2RAD: f64 = f64::from_bits(0x3f91_df46_a250_6b91);
    let step = -(progress as f64) / (maxr as f64 * 10.0);
    let mut angle = progress as f64 / 10.0;
    let mut cos_tab = Vec::with_capacity(maxr as usize);
    let mut sin_tab = Vec::with_capacity(maxr as usize);
    for _ in 0..maxr {
        let radians = angle * DEG2RAD;

        cos_tab.push((radians.cos() * 256.0) as i32);
        sin_tab.push((radians.sin() * 256.0) as i32);
        angle += step;
    }
    let src = std::mem::take(&mut texture.rgba);
    let mut out = vec![0u8; src.len()];
    let stride = width as usize;
    for y in 0..height {
        for x in 0..width {
            let dx = x - cx;
            let dy = y - cy;
            let dist = (((dx * dx + dy * dy) as f64).sqrt()) as usize;
            let r = dist.min(cos_tab.len() - 1);
            let (sin, cos) = (i64::from(sin_tab[r]), i64::from(cos_tab[r]));
            let mut sx = ((-dy * sin + dx * cos) >> 8) + cx;
            let mut sy = ((dx * sin + cos * dy) >> 8) + cy;
            sx = sx.clamp(0, width - 1);
            sy = sy.clamp(0, height - 1);
            let from = (sy as usize * stride + sx as usize) * 4;
            let to = (y as usize * stride + x as usize) * 4;
            out[to..to + 4].copy_from_slice(&src[from..from + 4]);
        }
    }
    texture.rgba = out;
}

fn whirlpool_maxr(width: i64, height: i64) -> i64 {
    let hypot = ((width * width + height * height) as f64).sqrt();
    ((hypot + 1.0) * 0.5 + 1.0) as i64
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub enum RasterAxis {
    Horizontal,

    Vertical,

    Both,
}

pub fn apply_raster(texture: &mut Texture, amplitude: i64, phase: i64, axis: RasterAxis) {
    let width = texture.width as i64;
    let height = texture.height as i64;
    if width == 0 || height == 0 {
        return;
    }

    const DEG2RAD_F32: f32 = 0.017_453_292;
    let (x0, y0) = (0i64, 0i64);
    let (x1, y1) = (width - 1, height - 1);
    let amp = amplitude as f64;
    let amp_x = if axis == RasterAxis::Vertical { 0.0 } else { amp };
    let amp_y = if axis == RasterAxis::Horizontal { 0.0 } else { amp };
    let sx_max = (x1 - 1).max(0);
    let src = std::mem::take(&mut texture.rgba);
    let mut out = vec![0u8; src.len()];
    let stride = width as usize;
    for y in y0..=y1 {
        let angle_y = (y + phase) as f32 * DEG2RAD_F32;

        let shift_x = (f64::from(angle_y).sin() * amp_x) as i64;
        for x in x0..=x1 {
            let angle_x = (x + phase) as f32 * DEG2RAD_F32;
            let shift_y = (f64::from(angle_x).cos() * amp_y) as i64;
            let sx = ((x - x0) + shift_x).clamp(0, sx_max);
            let sy = (y + shift_y).clamp(y0, y1);
            let from = (sy as usize * stride + sx as usize) * 4;
            let to = (y as usize * stride + x as usize) * 4;
            out[to..to + 4].copy_from_slice(&src[from..from + 4]);
        }
    }
    texture.rgba = out;
}
