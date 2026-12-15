use super::Texture;

fn texel(src: &[u8], w: i64, h: i64, x: i64, y: i64) -> [u8; 4] {
    if x < 0 || y < 0 || x >= w || y >= h {
        return [0, 0, 0, 0];
    }
    let i = (y as usize * w as usize + x as usize) * 4;
    [src[i], src[i + 1], src[i + 2], src[i + 3]]
}

fn luma(px: &[u8]) -> u32 {
    (u32::from(px[0]) * 77 + u32::from(px[1]) * 150 + u32::from(px[2]) * 29) >> 8
}

pub fn apply_rotation(texture: &mut Texture, degrees: i64) {
    *texture = yu_gfx::surface::rotation::apply_new(texture, degrees);
}

pub fn apply_saido(texture: &mut Texture, sat: i64) {
    let set = sat as i32;
    for px in texture.rgba.chunks_exact_mut(4) {
        let l = (i32::from(px[0]) + i32::from(px[1]) + i32::from(px[2])) / 3;
        if set < 0x80 {
            let k = 0x80 - set;
            for c in 0..3 {
                let d = l - i32::from(px[c]);
                px[c] = (i32::from(px[c]) + ((d * k) >> 7)) as u8;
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
        for c in 0..3 {
            px[c] = (i32::from(px[c]) + off).clamp(0, 255) as u8;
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
    let src = texture.rgba.clone();
    for by in (0..h).step_by(n as usize) {
        for bx in (0..w).step_by(n as usize) {
            let si = ((by * w + bx) * 4) as usize;
            let p = [src[si], src[si + 1], src[si + 2], src[si + 3]];
            for y in by..(by + n).min(h) {
                for x in bx..(bx + n).min(w) {
                    let di = ((y * w + x) * 4) as usize;
                    texture.rgba[di..di + 4].copy_from_slice(&p);
                }
            }
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq)]
enum BlurChannels {
    Rgb,

    Rgba,

    AlphaMask,
}

fn box_blur_pass(
    src: &[u8],
    w: i64,
    h: i64,
    r: i64,
    horizontal: bool,
    ch: BlurChannels,
) -> Vec<u8> {
    let mut out = vec![0u8; src.len()];
    for y in 0..h {
        for x in 0..w {
            let (lo, hi) = if horizontal {
                ((x - r).max(0), (x + r).min(w - 1))
            } else {
                ((y - r).max(0), (y + r).min(h - 1))
            };
            let mut acc = [0u32; 4];
            for k in lo..=hi {
                let p = if horizontal {
                    texel(src, w, h, k, y)
                } else {
                    texel(src, w, h, x, k)
                };
                match ch {
                    BlurChannels::Rgb | BlurChannels::Rgba => {
                        for c in 0..3 {
                            acc[c] += u32::from(p[c]);
                        }
                        if ch == BlurChannels::Rgba {
                            acc[3] += u32::from(p[3]);
                        }
                    }
                    BlurChannels::AlphaMask => acc[3] += u32::from(p[3]),
                }
            }
            let cnt = (hi - lo + 1) as u32;
            let di = (y as usize * w as usize + x as usize) * 4;
            match ch {
                BlurChannels::Rgb => {
                    for c in 0..3 {
                        out[di + c] = (acc[c] / cnt) as u8;
                    }

                    out[di + 3] = src[di + 3];
                }
                BlurChannels::Rgba => {
                    for c in 0..4 {
                        out[di + c] = (acc[c] / cnt) as u8;
                    }
                }
                BlurChannels::AlphaMask => out[di + 3] = (acc[3] / cnt) as u8,
            }
        }
    }
    out
}

fn blur_pass_in_place(texture: &mut Texture, radius: i64, horizontal: bool, ch: BlurChannels) {
    let r = radius.max(0);
    if r == 0 {
        return;
    }
    let (w, h) = (texture.width as i64, texture.height as i64);
    if w == 0 || h == 0 {
        return;
    }
    texture.rgba = box_blur_pass(&texture.rgba, w, h, r, horizontal, ch);
}

fn blur_two_pass(texture: &mut Texture, radius: i64, ch: BlurChannels) {
    let r = radius.max(0);
    if r == 0 {
        return;
    }
    let (w, h) = (texture.width as i64, texture.height as i64);
    if w == 0 || h == 0 {
        return;
    }
    let mid = box_blur_pass(&texture.rgba, w, h, r, true, ch);
    texture.rgba = box_blur_pass(&mid, w, h, r, false, ch);
}

pub fn apply_blur(texture: &mut Texture, radius: i64, alpha_aware: bool) {
    blur_two_pass(
        texture,
        radius,
        if alpha_aware {
            BlurChannels::Rgba
        } else {
            BlurChannels::Rgb
        },
    );
}

pub fn apply_blur_h(texture: &mut Texture, radius: i64, alpha_aware: bool) {
    blur_pass_in_place(
        texture,
        radius,
        true,
        if alpha_aware {
            BlurChannels::Rgba
        } else {
            BlurChannels::Rgb
        },
    );
}

pub fn apply_blur_v(texture: &mut Texture, radius: i64, alpha_aware: bool) {
    blur_pass_in_place(
        texture,
        radius,
        false,
        if alpha_aware {
            BlurChannels::Rgba
        } else {
            BlurChannels::Rgb
        },
    );
}

pub fn apply_blur_alpha_mask(texture: &mut Texture, radius: i64) {
    blur_two_pass(texture, radius, BlurChannels::AlphaMask);
}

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
    let src = texture.rgba.clone();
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
            texture.rgba[to..to + 4].copy_from_slice(&src[from..from + 4]);
        }
    }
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
    let amp_x = if axis == RasterAxis::Vertical {
        0.0
    } else {
        amp
    };
    let amp_y = if axis == RasterAxis::Horizontal {
        0.0
    } else {
        amp
    };
    let sx_max = (x1 - 1).max(0);
    let src = texture.rgba.clone();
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
            texture.rgba[to..to + 4].copy_from_slice(&src[from..from + 4]);
        }
    }
}

pub fn apply_bitwise(lower: &mut Texture, upper: &Texture, xor: bool) {
    apply_bitwise_at(lower, upper, xor, 0, 0);
}

pub fn apply_bitwise_at(lower: &mut Texture, upper: &Texture, xor: bool, dx: i64, dy: i64) {
    let (uw, uh) = (upper.width as i64, upper.height as i64);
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
            let ui = (((uy0 + y) * upper.width + (ux0 + x)) * 4) as usize;
            let li = ((ty * lower.width + tx) * 4) as usize;
            for c in 0..3 {
                lower.rgba[li + c] = if xor {
                    lower.rgba[li + c] ^ upper.rgba[ui + c]
                } else {
                    lower.rgba[li + c] & upper.rgba[ui + c]
                };
            }
        }
    }
}

pub fn apply_sepia(texture: &mut Texture) {
    const C_R: i64 = 0x0011_e1400;
    const C_G: i64 = -0x4_6361;
    const C_B: i64 = -0x2c3_3311;
    fn trunc_div_2p20(x: i64) -> i64 {
        let corr = if x < 0 { (1 << 20) - 1 } else { 0 };
        (x + corr) >> 20
    }
    for px in texture.rgba.chunks_exact_mut(4) {
        let (r, g, b) = (i64::from(px[0]), i64::from(px[1]), i64::from(px[2]));
        let base = (117 * b + 601 * g + 306 * r) << 10;
        px[0] = trunc_div_2p20(base + C_R).clamp(0, 255) as u8;
        px[1] = trunc_div_2p20(base + C_G).clamp(0, 255) as u8;
        px[2] = trunc_div_2p20(base + C_B).clamp(0, 255) as u8;
    }
}

pub use yu_gfx::surface::merge::apply_merge_at_layers;

pub fn apply_merge(lower: &mut Texture, upper: &Texture, merge2: bool) {
    apply_merge_at(lower, upper, merge2, 0, 0);
}

pub fn apply_merge_layers(
    lower: &mut Texture,
    upper: &Texture,
    merge2: bool,
    src_layer_alpha: u32,
    dst_layer_alpha: u32,
) {
    if src_layer_alpha == 256 && (dst_layer_alpha == 256 || !merge2) {
        apply_merge_at(lower, upper, merge2, 0, 0);
        return;
    }
    apply_merge_at_layers(
        lower,
        upper,
        merge2,
        0,
        0,
        src_layer_alpha,
        if merge2 { dst_layer_alpha } else { 256 },
    );
}

pub fn apply_merge_at(lower: &mut Texture, upper: &Texture, merge2: bool, dx: i64, dy: i64) {
    apply_merge_at_layers(lower, upper, merge2, dx, dy, 256, 256)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn solid(w: u32, h: u32, px: [u8; 4]) -> Texture {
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

    /// `p0_tone_kernel_vectors_game.json` against the SDK run: MEIDO, AKARUSA, REVERSE and SAIDO
    /// (every SET boundary plus the random pixel samples, 5 152 pixels) are identical on the game
    /// build (kernels `0x42ef58 -> 0x42ea28`, `0x42bdd8 -> 0x42b8a8`, `0x42fc00 -> 0x42f6d0`,
    /// `0x42fce8 -> 0x42f7b8`, clamp table init `0x453650 -> 0x454f2c`).
    #[test]
    fn tone_kernel_vectors_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../../reverse/evidence/p0_tone_kernel_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../../reverse/evidence/p0_tone_kernel_vectors_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../../reverse/evidence/p0_tone_kernel_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "5");
    }

    /// `reverse/evidence/p0_tone_kernel_vectors.json` `saido` (real `0x42fce8`): every SET 0..256
    /// on the four shared sample pixels, the saturation boundary pixels and 250 random pixels.
    #[test]
    fn saido_matches_0474_real_kernel_vectors() {
        use crate::test_evidence::{get, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/p0_tone_kernel_vectors.flat.tsv"
        ));
        let texture = |pixels: &[i64]| {
            let mut rgba = Vec::new();
            for px in pixels.chunks(4) {
                rgba.extend(px.iter().map(|v| *v as u8));
            }
            Texture {
                width: 2,
                height: 2,
                rgba,
            }
        };
        let sample: [[u8; 4]; 4] = [
            [0, 64, 128, 7],
            [127, 128, 255, 200],
            [10, 100, 250, 0],
            [255, 0, 1, 255],
        ];
        let mut t = Texture {
            width: 2,
            height: 2,
            rgba: sample.iter().flatten().copied().collect(),
        };
        let mut checked = 0;
        for set in 0..=256 {
            apply_saido(&mut t, set);
            let want = nested_u8(get(&evidence, &format!("saido.samples.{set}")));
            assert_eq!(t.rgba, want, "SET={set}");
            t.rgba = sample.iter().flatten().copied().collect();
            checked += 4;
        }
        for set in [0, 1, 32, 64, 127, 128, 129, 130, 192, 200, 254, 255, 256] {
            let mut t = texture(&[
                10, 100, 250, 7, 250, 100, 10, 7, 0, 0, 0, 255, 255, 255, 255, 255,
            ]);
            apply_saido(&mut t, set);
            let want = nested_u8(get(&evidence, &format!("saido.boundary.{set}")));
            assert_eq!(t.rgba, want, "boundary SET={set}");
            checked += 4;
        }
        for i in crate::test_evidence::children(&evidence, "saido.samples.random") {
            let case = format!("saido.samples.random.{i}");
            let set = crate::test_evidence::int(get(&evidence, &format!("{case}.set")));
            let mut t = texture(
                &nested_u8(get(&evidence, &format!("{case}.in")))
                    .iter()
                    .map(|v| i64::from(*v))
                    .collect::<Vec<_>>(),
            );
            apply_saido(&mut t, set);
            let want = nested_u8(get(&evidence, &format!("{case}.out")));
            assert_eq!(t.rgba, want, "{case}");
            checked += 4;
        }
        assert_eq!(
            checked,
            crate::test_evidence::int(get(&evidence, "saido.pixels_verified")) as usize
        );
    }

    fn reference_saido(pixel: [u8; 4], set: i32) -> [u8; 4] {
        let mut out = pixel;
        let gray = (i32::from(pixel[0]) + i32::from(pixel[1]) + i32::from(pixel[2])) / 3;
        if set < 128 {
            for c in 0..3 {
                let delta = gray - i32::from(pixel[c]);
                out[c] = (i32::from(pixel[c]) + ((delta * (128 - set)) >> 7)) as u8;
            }
        } else {
            let mut gain = set - 128;
            for c in 0..3 {
                let value = i32::from(pixel[c]);
                let delta = value - gray;
                let trial = value + ((delta * (set - 128)) >> 7);
                if trial > 255 && delta != 0 {
                    gain = gain.min((255 - value) * 128 / delta);
                }
                if trial < 0 && delta != 0 {
                    gain = gain.min(-value * 128 / delta);
                }
            }
            for c in 0..3 {
                let value = i32::from(pixel[c]);
                out[c] = (value + (((value - gray) * gain) >> 7)) as u8;
            }
        }
        out
    }

    #[test]
    fn saido_full_set_domain_matches_independent_scalar_reference() {
        for pixel in [
            [250, 100, 10, 7],
            [0, 0, 0, 255],
            [255, 255, 255, 0],
            [255, 0, 0, 128],
            [0, 255, 0, 64],
            [0, 0, 255, 32],
            [1, 2, 3, 4],
            [254, 1, 127, 9],
        ] {
            for set in 0..=256 {
                let mut texture = solid(1, 1, pixel);
                apply_saido(&mut texture, set);
                assert_eq!(
                    texture.rgba,
                    reference_saido(pixel, set as i32),
                    "pixel={pixel:?} set={set}"
                );
            }
        }
    }

    #[test]
    fn saido_64_lerps_toward_plain_average() {
        let mut t = solid(1, 1, [200, 100, 0, 255]);
        apply_saido(&mut t, 64);
        assert_eq!(&t.rgba[0..3], &[150, 100, 50]);
        assert_eq!(t.rgba[3], 255, "alpha unchanged");
    }

    #[test]
    fn saido_192_above_neutral_shrinks_k_on_overflow() {
        let mut t = solid(1, 1, [200, 100, 0, 255]);
        apply_saido(&mut t, 192);
        assert_eq!(&t.rgba[0..3], &[200, 100, 0]);
    }

    #[test]
    fn akarusa_192_adds_64() {
        let mut t = solid(1, 1, [100, 50, 20, 255]);
        apply_akarusa(&mut t, 192);
        assert_eq!(&t.rgba[0..3], &[164, 114, 84]);
        assert_eq!(t.rgba[3], 255, "alpha unchanged");

        let mut hi = solid(1, 1, [250, 200, 10, 255]);
        apply_akarusa(&mut hi, 192);
        assert_eq!(&hi.rgba[0..3], &[255, 255, 74]);

        let mut mid = solid(1, 1, [12, 34, 56, 255]);
        apply_akarusa(&mut mid, 128);
        assert_eq!(&mid.rgba[0..3], &[12, 34, 56]);

        let mut lo = solid(1, 1, [10, 20, 30, 255]);
        apply_akarusa(&mut lo, 64);
        assert_eq!(&lo.rgba[0..3], &[0, 0, 0]);
    }

    #[test]
    fn sepia_uses_official_bgra_weights() {
        let mut t = solid(1, 1, [200, 100, 0, 255]);
        apply_sepia(&mut t);
        assert_eq!(&t.rgba[0..3], &[136, 118, 74]);
        assert_eq!(t.rgba[3], 255, "alpha unchanged");

        let mut g = solid(1, 1, [128, 128, 128, 255]);
        apply_sepia(&mut g);
        assert_eq!(&g.rgba[0..3], &[145, 127, 83]);
    }

    #[test]
    fn mono_threshold_splits_black_white() {
        let mut bright = solid(1, 1, [255, 255, 255, 255]);
        apply_mono(&mut bright, 160);
        assert_eq!(&bright.rgba[0..3], &[255, 255, 255]);
        let mut dim = solid(1, 1, [100, 100, 100, 255]);
        apply_mono(&mut dim, 160);
        assert_eq!(&dim.rgba[0..3], &[0, 0, 0]);
    }

    #[test]
    fn mosaic_fills_blocks_uniformly() {
        let mut t = Texture {
            width: 4,
            height: 4,
            rgba: (0..16u8).flat_map(|i| [i * 10, 0, 0, 255]).collect(),
        };
        apply_mosaic(&mut t, 4);
        let first = t.rgba[0];
        for x in 0..4 {
            assert_eq!(t.rgba[x * 4], first, "the whole block should be one color");
        }
    }

    #[test]
    fn blur_preserves_uniform_color() {
        let mut t = solid(8, 8, [120, 60, 30, 255]);
        apply_blur(&mut t, 8, false);
        assert!(t.rgba.chunks_exact(4).all(|p| p == [120, 60, 30, 255]));
    }

    #[test]
    fn blur2_is_horizontal_only() {
        let mut t = Texture {
            width: 3,
            height: 3,
            rgba: vec![0; 36],
        };
        t.rgba[(1 * 3 + 1) * 4] = 90;
        t.rgba[(1 * 3 + 1) * 4 + 3] = 200;
        apply_blur_h(&mut t, 1, false);
        let px = |x: usize, y: usize| &t.rgba[(y * 3 + x) * 4..(y * 3 + x) * 4 + 4];
        assert_eq!(
            &px(0, 0)[0..3],
            &[0, 0, 0],
            "the top row does not join the horizontal pass"
        );
        assert_eq!(&px(0, 1)[0..3], &[45, 0, 0], "left: (0+90)/2");
        assert_eq!(&px(1, 1)[0..3], &[30, 0, 0], "center: 90/3");
        assert_eq!(&px(2, 1)[0..3], &[45, 0, 0], "right: (90+0)/2");
        assert_eq!(px(1, 1)[3], 200, "flag=0: alpha keeps the source value");
    }

    #[test]
    fn blur3_is_vertical_only_and_keeps_source_alpha() {
        let mut t = Texture {
            width: 3,
            height: 3,
            rgba: vec![0; 36],
        };
        t.rgba[(1 * 3 + 1) * 4 + 1] = 90;
        t.rgba[(1 * 3 + 1) * 4 + 3] = 200;
        apply_blur_v(&mut t, 1, false);
        let px = |x: usize, y: usize| &t.rgba[(y * 3 + x) * 4..(y * 3 + x) * 4 + 4];
        assert_eq!(
            &px(0, 1)[0..3],
            &[0, 0, 0],
            "the left column does not join the vertical pass"
        );
        assert_eq!(px(1, 0)[1], 45, "top: (0+90)/2");
        assert_eq!(px(1, 1)[1], 30, "center: 90/3");
        assert_eq!(px(1, 2)[1], 45, "bottom: (90+0)/2");
        assert_eq!(
            px(1, 1)[3],
            200,
            "flag=0: alpha is copied from the source image"
        );
    }

    #[test]
    fn blur4_is_two_pass_box() {
        let mut t = Texture {
            width: 3,
            height: 3,
            rgba: vec![0; 36],
        };
        t.rgba[(1 * 3 + 1) * 4] = 90;
        apply_blur(&mut t, 1, false);
        let r = |x: usize, y: usize| t.rgba[(y * 3 + x) * 4];

        assert_eq!(r(1, 1), 10, "center: (0+30+0)/3");
        assert_eq!(r(0, 1), 15, "left: (0+45+0)/3");
        assert_eq!(r(1, 0), 15, "top: (0+30)/2");
        assert_eq!(r(0, 0), 22, "corner: (0+45)/2");
    }

    #[test]
    fn blur5_is_alpha_only_mask() {
        let mut t = Texture {
            width: 3,
            height: 3,
            rgba: vec![0; 36],
        };
        t.rgba[(1 * 3 + 1) * 4] = 200;
        t.rgba[(1 * 3 + 1) * 4 + 1] = 200;
        t.rgba[(1 * 3 + 1) * 4 + 2] = 200;
        t.rgba[(1 * 3 + 1) * 4 + 3] = 255;
        apply_blur_alpha_mask(&mut t, 1);
        let px = |x: usize, y: usize| &t.rgba[(y * 3 + x) * 4..(y * 3 + x) * 4 + 4];
        assert!(t
            .rgba
            .chunks_exact(4)
            .all(|p| p[0] == 0 && p[1] == 0 && p[2] == 0));

        assert_eq!(px(1, 1)[3], 28, "center: 85/3");
        assert_eq!(px(0, 1)[3], 42, "left: 127/3");
        assert_eq!(px(0, 0)[3], 63, "corner: 127/2");
    }

    #[test]
    fn alpha_aware_blur_averages_alpha_too() {
        let mut t = Texture {
            width: 3,
            height: 1,
            rgba: vec![0, 0, 0, 10, 100, 0, 0, 20, 200, 0, 0, 30],
        };
        apply_blur_h(&mut t, 1, true);
        assert_eq!(t.rgba[0], 50);
        assert_eq!(t.rgba[3], 15, "alpha joins the horizontal average");
        assert_eq!(t.rgba[7], 20, "three-pixel window: (10+20+30)/3");
        assert_eq!(t.rgba[11], 25);
    }

    #[test]
    fn zero_params_are_identity() {
        let base = solid(4, 4, [10, 20, 30, 255]);
        for f in [
            (|t: &mut Texture| apply_rotation(t, 0)) as fn(&mut Texture),
            |t: &mut Texture| apply_akarusa(t, 128),
        ] {
            let mut t = base.clone();
            f(&mut t);
            assert_eq!(t.rgba, base.rgba);
        }
        let mut t = base.clone();
        apply_blur(&mut t, 0, false);
        assert_eq!(t.rgba, base.rgba);
        let mut t = base.clone();
        apply_mosaic(&mut t, 1);
        assert_eq!(t.rgba, base.rgba);
        let mut t = base.clone();
        apply_raster(&mut t, 0, 0, RasterAxis::Horizontal);
        assert_eq!(t.rgba, base.rgba);
        let mut t = base.clone();
        apply_whirlpool(&mut t, 0);
        assert_eq!(t.rgba, base.rgba);
        let mut seed = 1u32;
        let mut t = base.clone();
        apply_diffusion(&mut t, 1, &mut seed);
        assert_eq!(t.rgba, base.rgba, "SET/2 = 0 ⇒ no swap");
    }

    #[test]
    fn merge_transparent_upper_keeps_lower() {
        let mut lower = solid(1, 1, [10, 20, 30, 255]);
        let upper = solid(1, 1, [200, 200, 200, 0]);
        apply_merge(&mut lower, &upper, false);
        assert_eq!(&lower.rgba[0..4], &[10, 20, 30, 255]);
    }

    #[test]
    fn merge2_opaque_upper_uses_merge_color_tail() {
        let mut lower = solid(1, 1, [10, 20, 30, 255]);
        let upper = solid(1, 1, [200, 100, 50, 255]);
        apply_merge(&mut lower, &upper, true);
        assert_eq!(&lower.rgba[0..4], &[200, 100, 50, 255]);

        let mut lower = solid(1, 1, [10, 20, 30, 255]);
        apply_merge(&mut lower, &upper, false);
        assert_eq!(&lower.rgba[0..4], &[200, 100, 50, 255]);
    }

    #[test]
    fn merge_lands_upper_at_offset_and_clips() {
        let mut lower = solid(8, 8, [10, 20, 30, 255]);
        let upper = solid(3, 2, [200, 100, 50, 255]);

        apply_merge_at_layers(&mut lower, &upper, false, 5, 4, 256, 256);
        let px = |x: usize, y: usize| &lower.rgba[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4];
        assert_eq!(
            &px(5, 4)[0..3],
            &[200, 100, 50],
            "the landing top-left = the upper-layer pixel"
        );
        assert_eq!(
            &px(7, 5)[0..3],
            &[200, 100, 50],
            "the landing bottom-right corner"
        );
        assert_eq!(
            &px(4, 4)[0..3],
            &[10, 20, 30],
            "left of the landing point stays uncovered"
        );
        assert_eq!(
            &px(7, 3)[0..3],
            &[10, 20, 30],
            "above the landing point stays uncovered"
        );

        let mut lower = solid(8, 8, [10, 20, 30, 255]);
        apply_merge_at_layers(&mut lower, &upper, false, 7, 7, 256, 256);
        let px = |x: usize, y: usize| &lower.rgba[(y * 8 + x) * 4..(y * 8 + x) * 4 + 4];
        assert_eq!(&px(7, 7)[0..3], &[200, 100, 50]);
        assert_eq!(&px(6, 7)[0..3], &[10, 20, 30]);
        assert_eq!(&px(7, 6)[0..3], &[10, 20, 30]);
    }

    #[test]
    fn bitwise_lands_upper_at_offset() {
        let mut lower = solid(4, 4, [0b1100_0000, 0, 0, 255]);
        let upper = solid(2, 2, [0b1010_0000, 0, 0, 255]);
        apply_bitwise_at(&mut lower, &upper, true, 2, 1);
        let px = |x: usize, y: usize| lower.rgba[(y * 4 + x) * 4];

        assert_eq!(px(2, 1), 0b0110_0000);
        assert_eq!(px(3, 2), 0b0110_0000);
        assert_eq!(px(1, 1), 0b1100_0000);
        assert_eq!(px(2, 0), 0b1100_0000);
    }

    #[test]
    fn merge_negative_offset_skips_upper_origin() {
        let mut lower = solid(4, 4, [10, 20, 30, 255]);
        let upper = solid(2, 2, [200, 100, 50, 255]);
        apply_merge_at_layers(&mut lower, &upper, false, -1, -1, 256, 256);
        let px = |x: usize, y: usize| &lower.rgba[(y * 4 + x) * 4..(y * 4 + x) * 4 + 4];

        assert_eq!(&px(0, 0)[0..3], &[200, 100, 50]);
        assert_eq!(&px(1, 1)[0..3], &[10, 20, 30]);
    }

    #[test]
    fn bitwise_applies_to_rgb_only() {
        let mut lower = solid(1, 1, [0b1100_0000, 0b1010_1010, 0xff, 200]);
        let upper = solid(1, 1, [0b1111_0000, 0b0101_0101, 0x0f, 0]);
        apply_bitwise(&mut lower, &upper, false);
        assert_eq!(&lower.rgba[0..4], &[0b1100_0000, 0b0000_0000, 0x0f, 200]);
        let mut lower = solid(1, 1, [0b1100_0000, 0, 0xff, 200]);
        let upper = solid(1, 1, [0b1111_0000, 0, 0x0f, 0]);
        apply_bitwise(&mut lower, &upper, true);
        assert_eq!(lower.rgba[0], 0b0011_0000);
    }

    fn merge_reference(lower: &Texture, upper: &Texture, merge2: bool) -> Texture {
        merge_reference_layers(lower, upper, merge2, 256, 256)
    }

    fn merge_reference_layers(
        lower: &Texture,
        upper: &Texture,
        merge2: bool,
        src_la: u32,
        dst_la: u32,
    ) -> Texture {
        let t1 = |d: i64, s: i64| d * s / 255;
        let t2 = |a: i64, s: i64| if a == 0 { 0 } else { 256 * s / a };
        let mut out = lower.clone();
        let w = out.width.min(upper.width);
        let h = out.height.min(upper.height);
        for y in 0..h {
            for x in 0..w {
                let ui = ((y * upper.width + x) * 4) as usize;
                let li = ((y * out.width + x) * 4) as usize;
                let la = i64::from(out.rgba[li + 3]);
                let ua = i64::from(upper.rgba[ui + 3]);
                let d = if merge2 {
                    la * i64::from(dst_la) >> 8
                } else {
                    la
                };
                let alpha;
                if src_la == 256 {
                    alpha = (d + ua - t1(d, ua)) & 255;
                    let weight = t2(alpha, ua);
                    for c in 0..3 {
                        let old = i64::from(out.rgba[li + c]);
                        let delta = i64::from(upper.rgba[ui + c]) - old;
                        out.rgba[li + c] = (old + (delta * weight >> 8)) as u8;
                    }
                } else if merge2 {
                    let t = (ua + 1) * d >> 8;
                    let w2 = (ua - t) * i64::from(src_la) >> 8;
                    alpha = (d + w2) & 255;
                    for c in 0..3 {
                        let old = i64::from(out.rgba[li + c]);
                        let delta = (i64::from(upper.rgba[ui + c]) - old) * i64::from(src_la) >> 8;
                        out.rgba[li + c] = (old + delta * ua / (alpha + 1)) as u8;
                    }
                } else {
                    let w2 = (ua - t1(la, ua)) * i64::from(src_la) >> 8;
                    alpha = (la + w2) & 255;
                    let weight = t2(alpha, ua) * i64::from(src_la);
                    for c in 0..3 {
                        let old = i64::from(out.rgba[li + c]);
                        let delta = i64::from(upper.rgba[ui + c]) - old;
                        out.rgba[li + c] = (old + (delta * weight >> 16)) as u8;
                    }
                }
                out.rgba[li + 3] = alpha as u8;
            }
        }
        out
    }

    #[test]
    fn merge_writes_alpha_so_cleared_target_stays_visible() {
        let mut lower = Texture {
            width: 2,
            height: 1,
            rgba: vec![0, 0, 0, 0, 0, 0, 0, 0],
        };
        let upper = Texture {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 255, 0, 0, 255],
        };
        apply_merge(&mut lower, &upper, false);
        assert_eq!(&lower.rgba[..4], &[255, 0, 0, 255]);
        assert_eq!(&lower.rgba[4..8], &[255, 0, 0, 255]);
    }

    #[test]
    fn merge_ignores_hidden_lower_rgb_where_lower_is_transparent() {
        let mut lower = Texture {
            width: 1,
            height: 1,
            rgba: vec![159, 117, 122, 0],
        };

        let upper = Texture {
            width: 1,
            height: 1,
            rgba: vec![255, 0, 0, 128],
        };
        apply_merge(&mut lower, &upper, false);
        assert_eq!(
            &lower.rgba[..3],
            &[255, 0, 0],
            "lower alpha=0 ⇒ its RGB must carry no weight"
        );
        assert_eq!(
            lower.rgba[3], 128,
            "the result alpha is exactly the upper alpha"
        );
    }

    #[test]
    fn merge_over_opaque_lower_is_plain_interpolation() {
        let mut lower = Texture {
            width: 1,
            height: 1,
            rgba: vec![40, 120, 200, 255],
        };
        let upper = Texture {
            width: 1,
            height: 1,
            rgba: vec![220, 30, 20, 128],
        };
        apply_merge(&mut lower, &upper, false);
        assert_eq!(lower.rgba[3], 255, "opaque lower layer ⇒ opaque result");
        assert_eq!(
            &lower.rgba[..3],
            &[130, 75, 110],
            "(220·128 + 40·127)/255 = 130, etc."
        );
    }

    #[test]
    fn merge_alpha_uses_normalized_over() {
        let mut lower = Texture {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 128],
        };
        let upper = Texture {
            width: 1,
            height: 1,
            rgba: vec![255, 0, 0, 160],
        };
        apply_merge(&mut lower, &upper, false);
        let expected = ((160u32 * 255 + 128 * (255 - 160) + 127) / 255) as u8;
        assert_eq!(lower.rgba[3], expected);

        assert_eq!(expected, 208);
    }

    #[test]
    fn layer_alpha_is_the_source_blend_strength() {
        let mk = || {
            (
                Texture {
                    width: 1,
                    height: 1,
                    rgba: vec![40, 120, 200, 255],
                },
                Texture {
                    width: 1,
                    height: 1,
                    rgba: vec![220, 30, 20, 128],
                },
            )
        };
        let run = |l: u32| {
            let (mut lo, up) = mk();
            apply_merge_layers(&mut lo, &up, false, l, 256);
            lo.rgba
        };

        let full = run(256);
        let half = run(128);
        let none = run(0);

        assert_eq!(
            full[..3],
            [130, 75, 110],
            "srcA=256 should be the standard over"
        );

        assert_eq!(none, [40, 120, 200, 255], "srcA=0 ⇒ lower layer unchanged");

        assert_eq!(half[..3], [85, 97, 155], "srcA=128 ⇒ half strength");
        assert_eq!(half[3], 255, "opaque lower layer ⇒ alpha is always 255");

        assert!(
            full[1] < half[1] && half[1] < none[1],
            "the green channel must be monotonic in layer alpha: full={} half={} none={}",
            full[1],
            half[1],
            none[1]
        );

        let (mut lo, up) = mk();
        apply_merge_layers(&mut lo, &up, false, 128, 256);
        assert_eq!(lo.rgba[3], 255, "opaque lower layer ⇒ a' is always 255");

        let mut cleared = Texture {
            width: 1,
            height: 1,
            rgba: vec![0, 0, 0, 0],
        };
        apply_merge_layers(&mut cleared, &up, false, 128, 256);
        assert_eq!(cleared.rgba[3], 64, "a' = ((128−0)·128)>>8 = 64");
    }

    #[test]
    fn layer_alpha_256_is_bit_identical_to_plain_merge() {
        for (lower_a, upper_a) in [(255u8, 255u8), (255, 128), (128, 200), (0, 137), (37, 219)] {
            for merge2 in [false, true] {
                let lower = Texture {
                    width: 1,
                    height: 1,
                    rgba: vec![41, 122, 203, lower_a],
                };
                let upper = Texture {
                    width: 1,
                    height: 1,
                    rgba: vec![219, 33, 21, upper_a],
                };
                let mut plain = lower.clone();
                apply_merge(&mut plain, &upper, merge2);
                let mut layered = lower.clone();
                apply_merge_layers(&mut layered, &upper, merge2, 256, 256);
                assert_eq!(
                    plain.rgba, layered.rgba,
                    "lower_a={lower_a} upper_a={upper_a} merge2={merge2}"
                );
            }
        }
    }

    #[test]
    fn merge_span_optimization_holds_with_layer_alpha() {
        let mut seed = 0x5eed_1234_9876_abcdu64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for case in 0..48 {
            let (lw, lh) = (6 + (next() % 7) as u32, 5 + (next() % 5) as u32);
            let (uw, uh) = (8 + (next() % 5) as u32, 6 + (next() % 4) as u32);
            let mut lower = Texture {
                width: lw,
                height: lh,
                rgba: vec![0; (lw * lh * 4) as usize],
            };
            let mut upper = Texture {
                width: uw,
                height: uh,
                rgba: vec![0; (uw * uh * 4) as usize],
            };
            for byte in lower.rgba.iter_mut() {
                *byte = (next() % 256) as u8;
            }

            for y in 0..uh {
                for x in 0..uw {
                    let i = ((y * uw + x) * 4) as usize;
                    let inside = y >= uh / 3 && y < uh - uh / 3 && x >= uw / 3 && x < uw - uw / 3;
                    if inside {
                        upper.rgba[i] = (next() % 256) as u8;
                        upper.rgba[i + 1] = (next() % 256) as u8;
                        upper.rgba[i + 2] = (next() % 256) as u8;
                        upper.rgba[i + 3] = (next() % 256) as u8;
                    }
                }
            }
            for (src_la, dst_la) in [(256u32, 256u32), (256, 128), (128, 256), (200, 64), (0, 96)] {
                for merge2 in [false, true] {
                    let expected = merge_reference_layers(&lower, &upper, merge2, src_la, dst_la);
                    let mut actual = lower.clone();
                    apply_merge_layers(&mut actual, &upper, merge2, src_la, dst_la);
                    assert_eq!(
                        actual, expected,
                        "case {case} merge2={merge2} src_la={src_la} dst_la={dst_la}"
                    );
                }
            }
        }
    }

    #[test]
    fn merge_span_optimization_is_bit_exact() {
        let mut seed = 0x0bad_f00d_dead_beefu64;
        let mut next = || {
            seed ^= seed << 13;
            seed ^= seed >> 7;
            seed ^= seed << 17;
            seed
        };
        for case in 0..64 {
            let lw = 1 + (next() % 31) as u32;
            let lh = 1 + (next() % 23) as u32;
            let uw = 1 + (next() % 35) as u32;
            let uh = 1 + (next() % 27) as u32;
            let mut lower = Texture {
                width: lw,
                height: lh,
                rgba: vec![0; (lw * lh * 4) as usize],
            };
            let mut upper = Texture {
                width: uw,
                height: uh,
                rgba: vec![0; (uw * uh * 4) as usize],
            };
            for byte in lower.rgba.iter_mut() {
                *byte = (next() % 256) as u8;
            }
            for byte in upper.rgba.iter_mut() {
                *byte = (next() % 256) as u8;
            }

            if case % 2 == 0 {
                let y = (next() % uh as u64) as usize;
                for byte in &mut upper.rgba[y * uw as usize * 4..(y + 1) * uw as usize * 4] {
                    *byte = 0;
                }
            }
            for merge2 in [false, true] {
                let expected = merge_reference(&lower, &upper, merge2);
                let mut actual = lower.clone();
                apply_merge(&mut actual, &upper, merge2);
                assert_eq!(
                    actual, expected,
                    "case {case} merge2={merge2} (lower {lw}x{lh}, upper {uw}x{uh})"
                );
            }
        }
    }

    fn grid(w: u32, h: u32) -> Texture {
        let mut rgba = Vec::with_capacity((w * h * 4) as usize);
        for y in 0..h {
            for x in 0..w {
                rgba.extend_from_slice(&[(x as u8) * 10, (y as u8) * 10, 7, 200]);
            }
        }
        Texture {
            width: w,
            height: h,
            rgba,
        }
    }

    fn px_at(t: &Texture, x: u32, y: u32) -> [u8; 4] {
        let i = ((y * t.width + x) * 4) as usize;
        [t.rgba[i], t.rgba[i + 1], t.rgba[i + 2], t.rgba[i + 3]]
    }

    #[test]
    fn diffusion_applies_two_pass_permutation_with_msvc_rand() {
        let mut seed = 1u32;
        let mut t = grid(2, 2);
        apply_diffusion(&mut t, 2, &mut seed);
        assert_eq!(px_at(&t, 0, 0), [0, 0, 7, 200], "P00 stays in place");
        assert_eq!(px_at(&t, 1, 0), [10, 10, 7, 200], "P11 lands at (1,0)");
        assert_eq!(px_at(&t, 0, 1), [0, 10, 7, 200], "P01 stays in place");
        assert_eq!(px_at(&t, 1, 1), [10, 0, 7, 200], "P10 lands at (1,1)");
        assert!(
            t.rgba.chunks_exact(4).all(|p| p[3] == 200),
            "DIFFUSION swaps RGB only; alpha stays"
        );
    }

    #[test]
    fn diffusion_below_two_is_identity() {
        let base = grid(3, 3);
        let mut seed = 1u32;
        let mut t = base.clone();
        apply_diffusion(&mut t, 1, &mut seed);
        assert_eq!(t.rgba, base.rgba);
        let mut t = base.clone();
        apply_diffusion(&mut t, 0, &mut seed);
        assert_eq!(t.rgba, base.rgba);
    }

    #[test]
    fn whirlpool_rotates_by_radius_table() {
        let mut t = grid(5, 5);
        apply_whirlpool(&mut t, 900);
        let base = grid(5, 5);
        assert_eq!(
            px_at(&t, 2, 2),
            [20, 20, 7, 200],
            "the center stays in place"
        );
        assert_eq!(px_at(&t, 3, 2), px_at(&base, 2, 2), "(3,2) ← (2,2)");
        assert_eq!(px_at(&t, 4, 2), px_at(&base, 3, 3), "(4,2) ← (3,3)");
        assert_eq!(px_at(&t, 2, 3), px_at(&base, 1, 2), "(2,3) ← (1,2)");
        assert_eq!(px_at(&t, 0, 0), px_at(&base, 2, 0), "(0,0) ← (2,0)");
    }

    #[test]
    fn whirlpool_zero_progress_is_identity() {
        let base = grid(5, 5);
        let mut t = base.clone();
        apply_whirlpool(&mut t, 0);
        assert_eq!(t.rgba, base.rgba);
    }

    #[test]
    fn raster_horizontal_shifts_row_by_sin() {
        let mut t = grid(5, 1);
        apply_raster(&mut t, 2, 60, RasterAxis::Horizontal);
        let base = grid(5, 1);
        assert_eq!(px_at(&t, 0, 0), px_at(&base, 1, 0));
        assert_eq!(px_at(&t, 1, 0), px_at(&base, 2, 0));
        assert_eq!(px_at(&t, 2, 0), px_at(&base, 3, 0));
        assert_eq!(px_at(&t, 3, 0), px_at(&base, 3, 0), "clamped to x1-1");
        assert_eq!(
            px_at(&t, 4, 0),
            px_at(&base, 3, 0),
            "the last column clamps to x1-1 as well"
        );
    }

    #[test]
    fn raster_vertical_shifts_column_by_cos() {
        let mut t = grid(1, 5);
        apply_raster(&mut t, 1, 0, RasterAxis::Vertical);
        let base = grid(1, 5);
        assert_eq!(px_at(&t, 0, 0), px_at(&base, 0, 1));
        assert_eq!(px_at(&t, 0, 1), px_at(&base, 0, 2));
        assert_eq!(px_at(&t, 0, 2), px_at(&base, 0, 3));
        assert_eq!(px_at(&t, 0, 3), px_at(&base, 0, 4));
        assert_eq!(px_at(&t, 0, 4), px_at(&base, 0, 4), "clamped to y1");
    }

    #[test]
    fn raster3_combines_both_axes() {
        let mut t = grid(5, 5);
        apply_raster(&mut t, 2, 45, RasterAxis::Both);
        let base = grid(5, 5);
        assert_eq!(px_at(&t, 0, 0), px_at(&base, 1, 1));
        assert_eq!(px_at(&t, 2, 2), px_at(&base, 3, 3));
    }
}
