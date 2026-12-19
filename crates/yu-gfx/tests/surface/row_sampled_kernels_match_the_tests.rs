use yu_gfx::SizeU32;
use yu_gfx::surface::Texture;
use yu_gfx::surface::scale::*;
use yu_test_support::evidence;

use super::scale::reference_bilinear;
use super::scale::reference_nearest;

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
        let region = [x, y, x + (next() % 13) as i64 - 1, y + (next() % 13) as i64 - 1];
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
    let empty = SizeU32 { width: 0, height: 3 };
    assert!(bilinear(&tiny, empty, [0, 0, 0, 0], ScaleProfile::Modern).is_empty());
}

fn reference_size4(src: &Texture, size: SizeU32, region: [i64; 4], profile: ScaleProfile) -> Option<Vec<u8>> {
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
    let out = size4_supersample(&src, SizeU32 { width: 3, height: 3 }, full).unwrap();
    assert_eq!(px(&out, 0, 0, 3), [1, 11, 21, 31]);
    assert_eq!(px(&out, 1, 0, 3), [3, 13, 23, 33]);
    assert_eq!(px(&out, 2, 0, 3), [0; 4]);
    assert_eq!(px(&out, 0, 1, 3), [0; 4]);
    assert_eq!(px(&out, 1, 2, 3), [0; 4]);
    assert!(size4_supersample(&src, SizeU32 { width: 5, height: 4 }, full).is_some());
    assert!(size4_supersample(&src, SizeU32 { width: 6, height: 4 }, full).is_none());
    assert!(size4_supersample(&src, SizeU32 { width: 2, height: 5 }, full).is_none());
    let tight = size4_supersample(&src, SizeU32 { width: 3, height: 2 }, [1, 1, 3, 2]).unwrap();
    assert_eq!(tight, vec![0u8; 3 * 2 * 4]);
    let uniform = Texture {
        width: 4,
        height: 4,
        rgba: vec![7, 70, 140, 200].repeat(16),
    };
    let out = size4_supersample(&uniform, SizeU32 { width: 4, height: 4 }, [0, 0, 3, 3]).unwrap();
    assert_eq!(px(&out, 1, 1, 4), [7, 70, 140, 200]);
    assert_eq!(px(&out, 0, 0, 4), [7, 70, 140, 200]);
}

pub(super) fn generated(width: u32, height: u32) -> Texture {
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

#[test]
fn profiles_match_the_startup_kernel_selection() {
    use yu_test_support::evidence::get;
    let evidence = evidence!("default_paths.flat.tsv");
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
    assert_eq!(list("size4_divide_pointer"), vec![level1.clone(), level1.clone()]);
    assert_eq!(list("size4_pavgb_pointer"), vec![level2.clone(), level2.clone()]);
    assert_eq!(level2, level3, "levels 2 and 3 share the pavgb kernel");
    assert_eq!(list("size2_cpu_feature_0"), vec!["0x41004c".to_string()]);
    assert_eq!(list("size2_cpu_feature_1"), vec!["0x410c34".to_string()]);
    assert_ne!(level1, level2, "level 1 (divide) and level 2 (pavgb) differ");
    assert_eq!(
        ScaleProfile::default(),
        ScaleProfile::Modern,
        "a modern Windows host reaches level 3"
    );
}
