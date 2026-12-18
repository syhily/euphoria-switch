use yu_gfx::surface::scale::*;
use yu_gfx::surface::Texture;
use yu_gfx::SizeU32;
use yu_test_support::{evidence, repo_str};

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

#[test]
fn default_paths_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("default_paths.flat.tsv");
    let game = evidence!("default_paths_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("default_paths_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "5");
}

#[test]
fn hundredth_starts_match_the_0474_worker() {
    let evidence = repo_str!("/reverse/evidence/cgact_pixels.tsv");
    let mut checked = 0;
    for line in evidence
        .lines()
        .filter(|line| line.starts_with("size2_fx_"))
    {
        let columns: Vec<&str> = line.split('\t').collect();
        assert_eq!(columns.len(), 7, "{line}");
        let (layers, command, width, height, expected) =
            (columns[1], columns[2], columns[4], columns[5], columns[6]);
        let mut pixels = Vec::new();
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
