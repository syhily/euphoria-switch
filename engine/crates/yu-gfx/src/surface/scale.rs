use crate::SizeU32;

use super::Texture;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ScaleProfile {
    #[default]
    Modern,
    Legacy,
}

fn axis(start: i64, end: i64, output: u32, index: u32) -> (i64, i64) {
    let rx = end - start;
    let dw = i64::from(output) * 100;
    let den = if dw == 100 { 100 } else { dw - 100 };
    let fraction = (start % 100) * 256 / 100;
    let (a, b) = if dw < rx {
        (fraction, 0)
    } else {
        (0, fraction)
    };
    let mapped = rx * (i64::from(index) * 256 + a) / den + b;
    (start / 100 + (mapped >> 8), mapped & 255)
}

#[inline]
fn row(src: &Texture, y: i64) -> Option<&[u8]> {
    if y < 0 || y >= i64::from(src.height) {
        return None;
    }
    let start = y as usize * src.width as usize * 4;
    Some(&src.rgba[start..start + src.width as usize * 4])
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

fn texel(src: &Texture, x: i64, y: i64) -> [u8; 4] {
    if x < 0 || y < 0 || x >= i64::from(src.width) || y >= i64::from(src.height) {
        return [0; 4];
    }
    let at = (y as usize * src.width as usize + x as usize) * 4;
    [
        src.rgba[at],
        src.rgba[at + 1],
        src.rgba[at + 2],
        src.rgba[at + 3],
    ]
}

pub fn nearest(src: &Texture, size: SizeU32, region: [i64; 4]) -> Vec<u8> {
    let [left, top, right, bottom] = region;
    let width = (right - left + 1).max(1);
    let height = (bottom - top + 1).max(1);
    let step_x = (width << 16) / i64::from(size.width);
    let step_y = (height << 16) / i64::from(size.height);
    let mut out = vec![0u8; size.width as usize * size.height as usize * 4];
    let stride = size.width as usize * 4;
    if stride == 0 {
        return out;
    }
    for (y, line) in out.chunks_exact_mut(stride).enumerate() {
        let sy = top + (y as i64 * step_y >> 16);
        let source = row(src, sy);
        for (x, pixel) in line.chunks_exact_mut(4).enumerate() {
            let sx = left + (x as i64 * step_x >> 16);
            pixel.copy_from_slice(&in_row(source, sx));
        }
    }
    out
}

fn bilinear_pixel(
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
            ScaleProfile::Modern => {
                top * u64::from(256 - fy) / 65536 + bottom * u64::from(fy) / 65536
            }
            ScaleProfile::Legacy => {
                let h0 = top / 256;
                let h1 = bottom / 256;
                (h0 * u64::from(256 - fy) + h1 * u64::from(fy)) / 256
            }
        };
        value as u8
    })
}

pub fn bilinear(src: &Texture, size: SizeU32, region: [i64; 4], profile: ScaleProfile) -> Vec<u8> {
    let [left, top, right, bottom] = region.map(|v| v * 100);
    bilinear_hundredths(src, size, [left, top, right, bottom], profile)
}

pub fn bilinear_hundredths(
    src: &Texture,
    size: SizeU32,
    region: [i64; 4],
    profile: ScaleProfile,
) -> Vec<u8> {
    let [left, top, right, bottom] = region;
    let mut out = vec![0u8; size.width as usize * size.height as usize * 4];
    let stride = size.width as usize * 4;
    if stride == 0 {
        return out;
    }
    for (y, line) in out.chunks_exact_mut(stride).enumerate() {
        let (iy, fy) = axis(top, bottom, size.height, y as u32);
        let upper = row(src, iy);
        let lower = row(src, iy + 1);
        if upper.is_none() && lower.is_none() {
            continue;
        }
        for (x, pixel) in line.chunks_exact_mut(4).enumerate() {
            let (ix, fx) = axis(left, right, size.width, x as u32);
            pixel.copy_from_slice(&bilinear_pixel(
                in_row(upper, ix),
                in_row(upper, ix + 1),
                in_row(lower, ix),
                in_row(lower, ix + 1),
                fx as u32,
                fy as u32,
                profile,
            ));
        }
    }
    out
}

/// `SIZE4=1` (dispatcher mode 41, RE-EUPHORIA.md §7.8b1): a partial 2x2 supersampler. It only
/// runs when the output fits the region; an upscale returns without writing. The main loops write
/// `x < out_w - 1` and `y < out_h - 2`; the engine leaves the last column and last two rows at the
/// allocation's previous contents, which have no official value, so this kernel returns them as
/// transparent black.
pub fn size4_supersample(src: &Texture, size: SizeU32, region: [i64; 4]) -> Option<Vec<u8>> {
    let [left, top, right, bottom] = region;
    let region_w = right - left + 1;
    let region_h = bottom - top + 1;
    if i64::from(size.width) > region_w || i64::from(size.height) > region_h {
        return None;
    }
    let map = |k: u32, out: u32, span: i64| -> i64 {
        ((i64::from(k) * 65536 / i64::from(2 * out)) * span) >> 8
    };
    let mut maps = |axis: &mut Vec<i64>, out: u32, span: i64| {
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
            [
                i32::from(t[0]),
                i32::from(t[1]),
                i32::from(t[2]),
                i32::from(t[3]),
            ]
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

fn average(pair: (u32, u32)) -> u32 {
    (u32::from(pair.0) + u32::from(pair.1) + 1) / 2
}

pub fn size4(
    src: &Texture,
    size: SizeU32,
    region: [i64; 4],
    profile: ScaleProfile,
) -> Option<Vec<u8>> {
    let ratio = src.width / size.width;
    if ratio == 0 {
        return None;
    }
    let ratio = ratio as i64;
    let [left, top, _, _] = region;
    let mut out = vec![0u8; size.width as usize * size.height as usize * 4];
    let stride = size.width as usize * 4;
    if stride == 0 {
        return Some(out);
    }
    for (y, line) in out.chunks_exact_mut(stride).enumerate() {
        let sy = top + y as i64 * ratio;
        let (upper, lower) = (row(src, sy), row(src, sy + 1));
        for (x, pixel) in line.chunks_exact_mut(4).enumerate() {
            let sx = left + x as i64 * ratio;
            if ratio == 1 {
                pixel.copy_from_slice(&in_row(upper, sx));
            } else if ratio == 2 && profile == ScaleProfile::Modern {
                let p00 = in_row(upper, sx);
                let p10 = in_row(lower, sx);
                let p01 = in_row(upper, sx + 1);
                let p11 = in_row(lower, sx + 1);
                for c in 0..4 {
                    pixel[c] = average((
                        average((u32::from(p00[c]), u32::from(p10[c]))),
                        average((u32::from(p01[c]), u32::from(p11[c]))),
                    )) as u8;
                }
            } else {
                let count = ratio * ratio;
                for c in 0..4 {
                    let mut sum = 0i16;
                    for r in 0..ratio {
                        for column in 0..ratio {
                            let sample = texel(src, sx + column, sy + r);
                            sum = sum.wrapping_add(i16::from(sample[c]));
                        }
                    }
                    pixel[c] = (sum as i32 / count as i32) as u8;
                }
            }
        }
    }
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn reference_nearest(src: &Texture, size: SizeU32, region: [i64; 4]) -> Vec<u8> {
        let [left, top, right, bottom] = region;
        let width = (right - left + 1).max(1);
        let height = (bottom - top + 1).max(1);
        let step_x = (width << 16) / i64::from(size.width);
        let step_y = (height << 16) / i64::from(size.height);
        let mut out = Vec::new();
        for y in 0..size.height {
            let sy = top + (i64::from(y) * step_y >> 16);
            for x in 0..size.width {
                let sx = left + (i64::from(x) * step_x >> 16);
                out.extend_from_slice(&texel(src, sx, sy));
            }
        }
        out
    }

    fn reference_bilinear(
        src: &Texture,
        size: SizeU32,
        region: [i64; 4],
        profile: ScaleProfile,
    ) -> Vec<u8> {
        let [left, top, right, bottom] = region;
        let mut out = Vec::new();
        for y in 0..size.height {
            let (iy, fy) = axis(top, bottom, size.height, y);
            for x in 0..size.width {
                let (ix, fx) = axis(left, right, size.width, x);
                out.extend_from_slice(&bilinear_pixel(
                    texel(src, ix, iy),
                    texel(src, ix + 1, iy),
                    texel(src, ix, iy + 1),
                    texel(src, ix + 1, iy + 1),
                    fx as u32,
                    fy as u32,
                    profile,
                ));
            }
        }
        out
    }

    /// The row-sampled kernels are a pure speedup: every pixel equals the per-texel reference,
    /// including the zero-filled out-of-range rows and columns of §7.8a.
    #[test]
    fn row_sampled_kernels_match_the_per_texel_reference() {
        let mut state = 0x9e37_79b9_7f4a_7c15u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for case in 0..220 {
            let (w, h) = (1 + next() % 7, 1 + next() % 6);
            let src = Texture {
                width: w as u32,
                height: h as u32,
                rgba: (0..w * h * 4).map(|_| next() as u8).collect(),
            };
            let size = SizeU32 {
                width: 1 + (next() % 9) as u32,
                height: 1 + (next() % 9) as u32,
            };
            let x = (next() % 13) as i64 - 3;
            let y = (next() % 13) as i64 - 3;
            let region = [
                x,
                y,
                x + (next() % 13) as i64 - 1,
                y + (next() % 13) as i64 - 1,
            ];
            let hundredths = region.map(|v| v * 100 + (next() % 100) as i64);
            for profile in [ScaleProfile::Modern, ScaleProfile::Legacy] {
                assert_eq!(
                    bilinear_hundredths(&src, size, hundredths, profile),
                    reference_bilinear(&src, size, hundredths, profile),
                    "bilinear case {case} src={w}x{h} dst={size:?} region={hundredths:?}"
                );
            }
            assert_eq!(
                nearest(&src, size, region),
                reference_nearest(&src, size, region),
                "nearest case {case} src={w}x{h} dst={size:?} region={region:?}"
            );
        }
        let tiny = Texture {
            width: 1,
            height: 1,
            rgba: vec![10, 20, 30, 200],
        };
        let size = SizeU32 {
            width: 1024,
            height: 768,
        };
        assert_eq!(
            bilinear(&tiny, size, [0, 0, 1023, 767], ScaleProfile::Modern),
            reference_bilinear(&tiny, size, [0, 0, 102300, 76700], ScaleProfile::Modern)
        );
        let empty = SizeU32 {
            width: 0,
            height: 3,
        };
        assert!(bilinear(&tiny, empty, [0, 0, 0, 0], ScaleProfile::Modern).is_empty());
    }

    fn reference_size4(
        src: &Texture,
        size: SizeU32,
        region: [i64; 4],
        profile: ScaleProfile,
    ) -> Option<Vec<u8>> {
        let ratio = (src.width / size.width) as i64;
        let [left, top, _, _] = region;
        let mut out = Vec::new();
        for y in 0..size.height {
            for x in 0..size.width {
                let sx = left + i64::from(x) * ratio;
                let sy = top + i64::from(y) * ratio;
                let mut pixel = [0u8; 4];
                if ratio == 1 {
                    pixel = texel(src, sx, sy);
                } else if ratio == 2 && profile == ScaleProfile::Modern {
                    let p00 = texel(src, sx, sy);
                    let p10 = texel(src, sx, sy + 1);
                    let p01 = texel(src, sx + 1, sy);
                    let p11 = texel(src, sx + 1, sy + 1);
                    for c in 0..4 {
                        pixel[c] = average((
                            average((u32::from(p00[c]), u32::from(p10[c]))),
                            average((u32::from(p01[c]), u32::from(p11[c]))),
                        )) as u8;
                    }
                } else {
                    let count = ratio * ratio;
                    for c in 0..4 {
                        let mut sum = 0i16;
                        for r in 0..ratio {
                            for column in 0..ratio {
                                let sample = texel(src, sx + column, sy + r);
                                sum = sum.wrapping_add(i16::from(sample[c]));
                            }
                        }
                        pixel[c] = (sum as i32 / count as i32) as u8;
                    }
                }
                out.extend_from_slice(&pixel);
            }
        }
        Some(out)
    }

    /// The row-sampled box filter is a pure speedup: every pixel equals the per-texel
    /// reference for the ratio 1 copy, the pavgb `r=2` kernel and the generic ratios,
    /// including the zero-filled out-of-range samples (§7.8b).
    #[test]
    fn row_sampled_size4_matches_the_per_texel_reference() {
        let mut state = 0xd1b5_4a32_d192_ed03u64;
        let mut next = move || {
            state ^= state << 13;
            state ^= state >> 7;
            state ^= state << 17;
            state
        };
        for case in 0..200 {
            let (w, h) = (1 + next() % 9, 1 + next() % 7);
            let src = Texture {
                width: w as u32,
                height: h as u32,
                rgba: (0..w * h * 4).map(|_| next() as u8).collect(),
            };
            let size = SizeU32 {
                width: 1 + (next() % 5) as u32,
                height: 1 + (next() % 5) as u32,
            };
            let x = (next() % 7) as i64 - 2;
            let y = (next() % 7) as i64 - 2;
            let region = [x, y, x + 3, y + 3];
            if src.width / size.width == 0 {
                assert_eq!(size4(&src, size, region, ScaleProfile::Modern), None);
                continue;
            }
            for profile in [ScaleProfile::Modern, ScaleProfile::Legacy] {
                assert_eq!(
                    size4(&src, size, region, profile),
                    reference_size4(&src, size, region, profile),
                    "case {case} src={w}x{h} dst={size:?} region={region:?} {profile:?}"
                );
            }
        }
    }

    /// §7.8b1: `SIZE4=1` on the linear source `p(i)=(i,10+i,20+i,30+i)`. Only `x < out_w-1`
    /// and `y < out_h-2` are written; an upscale writes nothing.
    #[test]
    fn size4_supersampler_matches_the_documented_vectors() {
        let source = |w: u32, h: u32| Texture {
            width: w,
            height: h,
            rgba: (0..w * h)
                .flat_map(|i| [i as u8, (10 + i) as u8, (20 + i) as u8, (30 + i) as u8])
                .collect(),
        };
        fn px(out: &[u8], x: usize, y: usize, w: usize) -> &[u8] {
            &out[(y * w + x) * 4..(y * w + x) * 4 + 4]
        }
        let src = source(5, 4);
        let full = [0, 0, 4, 3];
        let out = size4_supersample(
            &src,
            SizeU32 {
                width: 3,
                height: 3,
            },
            full,
        )
        .unwrap();
        assert_eq!(px(&out, 0, 0, 3), [1, 11, 21, 31]);
        assert_eq!(px(&out, 1, 0, 3), [3, 13, 23, 33]);
        assert_eq!(px(&out, 2, 0, 3), [0; 4]);
        assert_eq!(px(&out, 0, 1, 3), [0; 4]);
        assert_eq!(px(&out, 1, 2, 3), [0; 4]);
        // Equal output and region sizes still run; a larger output returns without writing.
        assert!(size4_supersample(
            &src,
            SizeU32 {
                width: 5,
                height: 4
            },
            full
        )
        .is_some());
        assert!(size4_supersample(
            &src,
            SizeU32 {
                width: 6,
                height: 4
            },
            full
        )
        .is_none());
        assert!(size4_supersample(
            &src,
            SizeU32 {
                width: 2,
                height: 5
            },
            full
        )
        .is_none());
        // Same size inside a smaller region: region (1,1)-(3,2), output 3x2 -> nothing is
        // written because the loops need at least two rows and columns.
        let tight = size4_supersample(
            &src,
            SizeU32 {
                width: 3,
                height: 2,
            },
            [1, 1, 3, 2],
        )
        .unwrap();
        assert_eq!(tight, vec![0u8; 3 * 2 * 4]);
        // A 4x4 source to 4x4 output: every written pixel samples the 2x2 blocks around its
        // own position; the centre of a uniform block is reproduced exactly.
        let uniform = Texture {
            width: 4,
            height: 4,
            rgba: vec![7, 70, 140, 200].repeat(16),
        };
        let out = size4_supersample(
            &uniform,
            SizeU32 {
                width: 4,
                height: 4,
            },
            [0, 0, 3, 3],
        )
        .unwrap();
        assert_eq!(px(&out, 1, 1, 4), [7, 70, 140, 200]);
        assert_eq!(px(&out, 0, 0, 4), [7, 70, 140, 200]);
    }

    fn generated(width: u32, height: u32) -> Texture {
        Texture {
            width,
            height,
            rgba: (0..width * height)
                .flat_map(|i| {
                    [
                        (37 * i + 11) as u8,
                        (73 * i + 7) as u8,
                        (29 * i + 101) as u8,
                        (53 * i + 23) as u8,
                    ]
                })
                .collect(),
        }
    }

    /// `reverse/evidence/default_paths.json`: the startup routine `0x403254` installs the
    /// divide kernel `0x40171c` only for CPU level ≤1 and the MMX2 `pavgb` kernel `0x4016d8`
    /// from level 2 on; the SIZE2 dispatcher sends CPU feature 0 to the direct kernel
    /// `0x41004c` and feature 1 to the threaded setup `0x410c34`. `ScaleProfile::Modern` is the
    /// level-2 selection (what a modern Windows host reaches), `Legacy` the level-1 one.
    #[test]
    fn profiles_match_the_startup_kernel_selection() {
        use crate::test_evidence::{get, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/default_paths.flat.tsv"
        ));
        let text = |path: &str| get(&evidence, path).trim_matches('"').to_string();
        let list = |path: &str| -> Vec<String> {
            get(&evidence, path)
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .filter(|s| !s.trim().is_empty())
                .map(|s| s.trim().trim_matches('"').to_string())
                .collect()
        };
        let level1 = text("startup_cpu_levels.level1");
        let level2 = text("startup_cpu_levels.level2");
        let level3 = text("startup_cpu_levels.level3");
        assert_eq!(
            list("size4_divide_pointer"),
            vec![level1.clone(), level1.clone()]
        );
        assert_eq!(
            list("size4_pavgb_pointer"),
            vec![level2.clone(), level2.clone()]
        );
        assert_eq!(level2, level3, "levels 2 and 3 share the pavgb kernel");
        assert_eq!(list("size2_cpu_feature_0"), vec!["0x41004c".to_string()]);
        assert_eq!(list("size2_cpu_feature_1"), vec!["0x410c34".to_string()]);
        assert_ne!(
            level1, level2,
            "level 1 (divide) and level 2 (pavgb) differ"
        );
        assert_eq!(
            ScaleProfile::default(),
            ScaleProfile::Modern,
            "a modern Windows host reaches level 3"
        );
    }

    /// `default_paths_game.json` against the SDK run: the startup CPU levels (which pointer the
    /// init installs for SIZE4), the SIZE2 setup chosen per CPU feature byte and the SIZE4 worker
    /// kernel per pointer are identical on the game build (setups `0x410c34 -> 0x410f8c`,
    /// `0x41004c -> 0x4103a4`, worker `0x41cffc -> 0x41d4e0`; the divide / pavgb helpers are
    /// byte-identical at the same addresses).
    #[test]
    fn default_paths_are_identical_on_the_game_build() {
        use crate::test_evidence::{get, rows};
        let sdk = rows(include_str!(
            "../../../../../reverse/evidence/default_paths.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../../reverse/evidence/default_paths_game.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len());
        for (path, value) in &sdk {
            assert_eq!(get(&game, path), value, "{path}");
        }
        let diff = rows(include_str!(
            "../../../../../reverse/evidence/default_paths_game_diff.flat.tsv"
        ));
        assert_eq!(get(&diff, "differing_leaves"), "0");
        assert_eq!(get(&diff, "identical_cases"), "5");
    }

    /// `reverse/evidence/cgact_pixels.tsv` rows `size2_fx_*` (real CGACT entry with the threaded
    /// worker): an 8x1 ramp scaled to 1x1 / 3x1 from a fractional start, so the `f` weight of the
    /// hundredth axis selects the tap. The fixture, the command and the expected pixels all come
    /// from the evidence row.
    #[test]
    fn hundredth_starts_match_the_0474_worker() {
        let evidence = include_str!("../../../../../reverse/evidence/cgact_pixels.tsv");
        let mut checked = 0;
        for line in evidence
            .lines()
            .filter(|line| line.starts_with("size2_fx_"))
        {
            let columns: Vec<&str> = line.split('\t').collect();
            // name | layers | command | target | width | height | expected pixels
            assert_eq!(columns.len(), 7, "{line}");
            let (layers, command, width, height, expected) =
                (columns[1], columns[2], columns[4], columns[5], columns[6]);
            let mut pixels = Vec::new();
            // `<name>:<w>x<h>:<r,g,b,a>;<r,g,b,a>;...` — one layer, the prefix rides on the first pixel
            let pixel_list = layers.rsplit_once(':').expect("layer spec").1;
            for pixel in pixel_list.split(';') {
                let byte: Vec<u8> = pixel
                    .split(',')
                    .map(|v| v.parse().expect("layer byte"))
                    .collect();
                assert_eq!(byte.len(), 4, "{line}");
                pixels.extend_from_slice(&byte);
            }
            let src = Texture {
                width: 8,
                height: 1,
                rgba: pixels,
            };
            let mut fx = None;
            let mut fx2 = None;
            for kv in command.split(' ') {
                let (key, value) = kv.split_once('=').expect("key=value");
                match key {
                    "FX" => fx = Some(value.parse::<i64>().expect("fx")),
                    "FX2" => fx2 = Some(value.parse::<i64>().expect("fx2")),
                    _ => {}
                }
            }
            let (fx, fx2) = (fx.expect("FX"), fx2.expect("FX2"));
            let size = SizeU32 {
                width: width.parse().expect("width"),
                height: height.parse().expect("height"),
            };
            let out = bilinear_hundredths(&src, size, [fx, 0, fx2, 100], ScaleProfile::Modern);
            let want: Vec<u8> = expected
                .split(';')
                .flat_map(|px| px.split(',').map(|v| v.parse().expect("pixel byte")))
                .collect();
            assert_eq!(out, want, "{}", columns[0]);
            checked += 1;
        }
        assert_eq!(checked, 15);
    }

    #[test]
    fn threaded_matches_documented_differences() {
        let src = generated(3, 3);
        let size = SizeU32 {
            width: 5,
            height: 4,
        };
        let direct = bilinear(&src, size, [0, 0, 2, 2], ScaleProfile::Legacy);
        let threaded = bilinear(&src, size, [0, 0, 2, 2], ScaleProfile::Modern);
        for index in [5, 7, 10, 11, 12, 13, 14] {
            assert_ne!(
                &direct[index * 4..index * 4 + 4],
                &threaded[index * 4..index * 4 + 4],
                "index={index}"
            );
        }
        for (index, expected) in [
            (5, [84, 152, 157, 127]),
            (7, [121, 54, 187, 181]),
            (10, [158, 212, 131, 149]),
            (11, [134, 121, 146, 176]),
            (12, [110, 29, 159, 201]),
            (13, [128, 67, 174, 143]),
            (14, [146, 103, 189, 84]),
        ] {
            assert_eq!(
                &threaded[index * 4..index * 4 + 4],
                &expected,
                "index={index}"
            );
        }
    }

    #[test]
    fn direct_boundary_weights_match_documented_vectors() {
        assert_eq!(ScaleProfile::default(), ScaleProfile::Modern);
        let p00 = [10, 20, 30, 40];
        let p01 = [50, 60, 70, 80];
        let p10 = [90, 100, 110, 120];
        let p11 = [130, 140, 150, 160];
        for (fx, expected) in [
            (0, [50, 60, 70, 80]),
            (1, [50, 60, 70, 80]),
            (127, [69, 79, 89, 99]),
            (128, [70, 80, 90, 100]),
            (254, [89, 99, 109, 119]),
            (255, [89, 99, 109, 119]),
        ] {
            assert_eq!(
                bilinear_pixel(p00, p01, p10, p11, fx, 128, ScaleProfile::Legacy),
                expected,
                "fx={fx}"
            );
        }
        for (fy, expected) in [
            (0, [10, 20, 30, 40]),
            (1, [10, 20, 30, 40]),
            (127, [49, 59, 69, 79]),
            (128, [50, 60, 70, 80]),
            (254, [89, 99, 109, 119]),
            (255, [89, 99, 109, 119]),
        ] {
            assert_eq!(
                bilinear_pixel(p00, p01, p10, p11, 0, fy, ScaleProfile::Legacy),
                expected,
                "fy={fy}"
            );
        }
    }

    #[test]
    fn bilinear_zero_fills_documented_out_of_range_regions() {
        let p00 = [10, 20, 30, 40];
        let p01 = [50, 60, 70, 80];
        let p10 = [90, 100, 110, 120];
        let p11 = [130, 140, 150, 160];
        let src = Texture {
            width: 2,
            height: 2,
            rgba: [p00, p01, p10, p11].concat(),
        };
        for profile in [ScaleProfile::Modern, ScaleProfile::Legacy] {
            for (region, size, expected) in [
                (
                    [-1, 0, 1, 0],
                    SizeU32 {
                        width: 3,
                        height: 1,
                    },
                    [[0; 4], p00, p01].concat(),
                ),
                (
                    [0, 0, 2, 0],
                    SizeU32 {
                        width: 3,
                        height: 1,
                    },
                    [p00, p01, [0; 4]].concat(),
                ),
                (
                    [0, -1, 0, 1],
                    SizeU32 {
                        width: 1,
                        height: 3,
                    },
                    [[0; 4], p00, p10].concat(),
                ),
                (
                    [0, 0, 0, 2],
                    SizeU32 {
                        width: 1,
                        height: 3,
                    },
                    [p00, p10, [0; 4]].concat(),
                ),
            ] {
                assert_eq!(bilinear(&src, size, region, profile), expected);
            }
        }
    }

    #[test]
    fn direct_downscale_matches_documented_vector() {
        let src = generated(5, 4);
        let expected = [
            [11, 7, 101, 23],
            [85, 153, 159, 129],
            [159, 43, 217, 235],
            [160, 170, 190, 36],
            [106, 60, 120, 142],
            [52, 78, 178, 248],
            [54, 78, 24, 50],
            [128, 224, 82, 156],
            [202, 114, 140, 6],
        ]
        .concat();
        assert_eq!(
            bilinear(
                &src,
                SizeU32 {
                    width: 3,
                    height: 3,
                },
                [0, 0, 4, 3],
                ScaleProfile::Legacy,
            ),
            expected
        );
    }

    #[test]
    fn size4_generic_ratios_and_wrapping_match_documented_rules() {
        let linear = |width, height| Texture {
            width,
            height,
            rgba: (0..width * height)
                .flat_map(|i| {
                    let i = i as u8;
                    [i, 10 + i, 20 + i, 30 + i]
                })
                .collect(),
        };
        let src = linear(5, 4);
        let expected = [0u8, 1, 2, 5, 6, 7, 10, 11, 12]
            .into_iter()
            .flat_map(|i| [i, 10 + i, 20 + i, 30 + i])
            .collect::<Vec<_>>();
        assert_eq!(
            size4(
                &src,
                SizeU32 {
                    width: 3,
                    height: 3,
                },
                [0, 0, 4, 3],
                ScaleProfile::Modern,
            ),
            Some(expected)
        );

        let src = linear(3, 3);
        let expected = [0u8, 1, 3, 4]
            .into_iter()
            .flat_map(|i| [i, 10 + i, 20 + i, 30 + i])
            .collect::<Vec<_>>();
        assert_eq!(
            size4(
                &src,
                SizeU32 {
                    width: 2,
                    height: 2,
                },
                [0, 0, 2, 2],
                ScaleProfile::Modern,
            ),
            Some(expected)
        );

        let src = Texture {
            width: 12,
            height: 12,
            rgba: vec![255; 12 * 12 * 4],
        };
        assert_eq!(
            size4(
                &src,
                SizeU32 {
                    width: 1,
                    height: 1,
                },
                [0, 0, 11, 11],
                ScaleProfile::Modern,
            ),
            Some(vec![56; 4])
        );
    }

    #[test]
    fn size4_uses_ratio_and_pavgb() {
        let src = Texture {
            width: 2,
            height: 2,
            rgba: vec![0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 3],
        };
        let size = SizeU32 {
            width: 1,
            height: 1,
        };
        assert_eq!(
            size4(&src, size, [0, 0, 1, 1], ScaleProfile::Modern),
            Some(vec![0, 0, 0, 1])
        );
        assert_eq!(
            size4(&src, size, [0, 0, 1, 1], ScaleProfile::Legacy),
            Some(vec![0, 0, 0, 0])
        );

        let src = Texture {
            width: 4,
            height: 4,
            rgba: (0..16).flat_map(|i| [i, 10 + i, 20 + i, 30 + i]).collect(),
        };
        let size = SizeU32 {
            width: 2,
            height: 2,
        };
        assert_eq!(
            size4(&src, size, [0, 0, 3, 3], ScaleProfile::Modern),
            Some(vec![
                3, 13, 23, 33, 5, 15, 25, 35, 11, 21, 31, 41, 13, 23, 33, 43
            ])
        );
        assert_eq!(
            size4(&src, size, [0, 0, 3, 3], ScaleProfile::Legacy),
            Some(vec![
                2, 12, 22, 32, 4, 14, 24, 34, 10, 20, 30, 40, 12, 22, 32, 42
            ])
        );
        assert_eq!(
            size4(
                &src,
                SizeU32 {
                    width: 5,
                    height: 4,
                },
                [0, 0, 3, 3],
                ScaleProfile::Modern,
            ),
            None
        );
    }
}
