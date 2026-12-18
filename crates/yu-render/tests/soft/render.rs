use yu_gfx::surface::composite::{blend_pixel_shader, layer_alpha, mul255};
use yu_gfx::surface::kernels::RowKernel;
use yu_gfx::{BlendMode, FilterMode};
use yu_render::core::{blit, Surface};
use yu_render::soft::texture::Texture;
use yu_test_support::{evidence, repo_str};
fn stage_reduce(src: [u8; 4], _layer: f64, a: f64, mode: BlendMode) -> (f64, f64, f64) {
    let tex = |i: usize| f64::from(src[i]) / 255.0;

    match mode.engine_effective() {
        BlendMode::Normal | BlendMode::Add => (tex(0), tex(1), tex(2)),
        BlendMode::Multiply | BlendMode::Darken => (
            tex(0) * a + (1.0 - a),
            tex(1) * a + (1.0 - a),
            tex(2) * a + (1.0 - a),
        ),
        _ => (tex(0) * a, tex(1) * a, tex(2) * a),
    }
}

use std::collections::BTreeMap;
use yu_gfx::surface::composite::blend_pixel;
use yu_render::soft::render::*;

#[test]
fn blend_normal_uses_source_alpha_squared_for_alpha_channel() {
    let out = blend_pixel(
        [0, 0, 0, 255],
        [255, 255, 255, 255],
        128,
        128,
        BlendMode::Normal,
    );
    assert_eq!(out, [128, 128, 128, 191]);
    let over_transparent = blend_pixel(
        [0, 0, 0, 0],
        [255, 255, 255, 255],
        128,
        128,
        BlendMode::Normal,
    );
    assert_eq!(over_transparent, [128, 128, 128, 64]);
}

#[test]
fn direct_normal_matches_row_kernel() {
    for value in [0, 1, 127, 128, 254, 255] {
        for layer_a in [0i16, 1, 127, 128, 254, 255, 256] {
            for pixel_alpha in [false, true] {
                let src = [value, 255 - value, value / 2, value];
                let dst = [255 - value, value, 200, 255 - value];
                let mut surface = Surface::new(1, 1, dst);
                draw_direct_normal(
                    &mut surface,
                    ImageRef {
                        width: 1,
                        height: 1,
                        rgba: &src,
                    },
                    0,
                    0,
                    false,
                    false,
                    layer_a,
                    pixel_alpha,
                    (0, 0, 1, 1),
                );
                let mut kernel = RowKernel::new(BlendMode::Normal, layer_a, pixel_alpha, 0, 1);
                assert_eq!(surface.rgba, kernel.blend(dst, src), "A={layer_a}");
            }
        }
    }
}

#[test]
fn blend_add_and_subtract() {
    assert_eq!(
        blend_pixel(
            [10, 20, 30, 255],
            [100, 100, 100, 255],
            128,
            128,
            BlendMode::Add
        ),
        [60, 70, 80, 255]
    );
    assert_eq!(
        blend_pixel(
            [100, 100, 100, 255],
            [200, 200, 200, 255],
            128,
            128,
            BlendMode::Subtract
        ),
        [61, 61, 61, 127]
    );
}

#[test]
fn blend_multiply_screen_lighten_darken_exclusion_opaque() {
    let dst = [100, 150, 200, 255];
    let src = [200, 100, 50, 255];
    assert_eq!(
        blend_pixel(dst, src, 255, 255, BlendMode::Multiply),
        [78, 59, 39, 255]
    );
    assert_eq!(
        blend_pixel(dst, src, 255, 255, BlendMode::Screen),
        [222, 191, 211, 255]
    );
    assert_eq!(
        blend_pixel(dst, src, 255, 255, BlendMode::Lighten),
        [200, 150, 200, 255]
    );
    assert_eq!(
        blend_pixel(dst, src, 255, 255, BlendMode::Darken),
        [100, 100, 50, 255]
    );
    assert_eq!(
        blend_pixel(dst, src, 255, 255, BlendMode::Exclusion),
        [143, 132, 172, 0]
    );
}

#[test]
fn draw_image_matches_game_build_compositor_grid() {
    use yu_test_support::evidence::{get, ints};
    let text = repo_str!("/reverse/evidence/cpu_blend_grid_game.tsv");
    let mm3 = evidence!("cpu_blend_mm3_game.flat.tsv");
    let entries = ints(get(&mm3, "grid"));
    let mut checked = 0;
    let mut seeded = 0;
    let mut enters_kernel = 0;
    for (line, entry) in text
        .lines()
        .skip(1)
        .filter(|line| !line.is_empty())
        .zip(entries.chunks(7))
    {
        let row: Vec<i32> = line.split('\t').map(|v| v.parse().unwrap()).collect();
        assert_eq!(row.len(), 22, "ten cell columns + three more output pixels");
        let [m, dst, src, a, sa, flag7e] = <[i32; 6]>::try_from(row[..6].to_vec()).unwrap();
        assert_eq!(
            entry[..6],
            [
                i64::from(m),
                i64::from(dst),
                i64::from(src),
                i64::from(a),
                i64::from(sa),
                i64::from(flag7e)
            ],
            "mm3 entries follow the grid order"
        );
        let mode = BlendMode::from_code(i64::from(m)).unwrap();
        let pixel_alpha = flag7e == 1;
        assert_eq!(
            entry[6] >= 0,
            m == 0 && pixel_alpha && a >= 256,
            "only those cells enter 0x4020f8"
        );
        enters_kernel += usize::from(entry[6] > 0);
        let mut surface = Surface::new(2, 2, [dst as u8, dst as u8, dst as u8, 255]);
        let source = vec![src as u8, src as u8, src as u8, sa as u8].repeat(4);
        draw_image(
            &mut surface,
            ImageRef {
                width: 2,
                height: 2,
                rgba: &source,
            },
            0.0,
            0.0,
            2.0,
            2.0,
            a as i16,
            mode,
            FilterMode::Point,
            None,
            pixel_alpha,
        );
        let recorded = |from: usize| -> [u8; 4] {
            [
                row[from] as u8,
                row[from + 1] as u8,
                row[from + 2] as u8,
                row[from + 3] as u8,
            ]
        };
        for (x, y, from) in [(1, 0, 10), (0, 1, 14), (1, 1, 18)] {
            assert_eq!(
                surface.pixel(x, y).unwrap(),
                recorded(from),
                "grid {line} at ({x},{y})"
            );
        }
        let first = surface.pixel(0, 0).unwrap();
        if entry[6] > 0 {
            let v = entry[6] as u32;
            let mut carry = [
                v & 0xff,
                (v >> 8) & 0xff,
                (v >> 16) & 0xff,
                (v >> 24) & 0xff,
            ];
            let model = yu_gfx::surface::kernels::blend(
                [dst as u8, dst as u8, dst as u8, 255],
                [src as u8, src as u8, src as u8, sa as u8],
                mode,
                a,
                pixel_alpha,
                yu_gfx::surface::kernels::KernelPath::Mmx,
                &mut carry,
                yu_gfx::surface::kernels::KernelBuild::Game,
            );
            assert_eq!(model, recorded(6), "seeded first pixel {line}");
            seeded += 1;
        } else {
            assert_eq!(first, recorded(6), "grid {line} at (0,0)");
        }
        checked += 1;
    }
    assert_eq!(checked, 23040);
    assert_eq!(seeded, enters_kernel);
}

#[test]
fn game_build_compositor_vectors_diff_report_matches_the_evidence() {
    use yu_test_support::evidence::{get, int};
    let sdk = evidence!("render_compositor_vectors.flat.tsv");
    let game = evidence!("render_compositor_vectors_game.flat.tsv");
    let report = evidence!("render_compositor_vectors_game_diff.flat.tsv");
    assert_eq!(sdk.len(), game.len(), "same leaves in both runs");
    for case in [
        "r1_z_order_and_reinsert",
        "r1_visibility_and_occluder",
        "r1_r2_nested_group_and_flag7e",
        "r2_coords_clipping_and_subdirty",
        "r2_normal_file_sx_sy",
        "r2_cpu_blend_modes",
        "r2_mask_transition_tid_ta",
        "r7_odd_and_1d_surfaces",
        "r2_mask_kernel_notes",
        "r2_cg_tid_ta_mask_pixels",
    ] {
        let prefix = format!("{case}.");
        let mut different = 0;
        for (path, value) in &sdk {
            if !path.starts_with(&prefix) {
                continue;
            }
            let got = get(&game, path);
            if got != value {
                let single_pixel = value.starts_with('[')
                    && !value.starts_with("[[")
                    && value.matches(',').count() == 3
                    && got.matches(',').count() == 3;
                let pixel_row = path.ends_with(".pixels")
                    && value.starts_with("[[")
                    && got.starts_with("[[")
                    && value.matches(',').count() == got.matches(',').count();
                assert!(
                    single_pixel || pixel_row,
                    "only 4-channel pixels differ: {path} {value} -> {got}"
                );
                different += 1;
            }
        }
        assert_eq!(
            get(&report, &format!("{case}.identical")) == "true",
            different == 0,
            "{case}"
        );
        assert_eq!(
            int(get(&report, &format!("{case}.different_leaves"))),
            different,
            "{case}"
        );
    }
}

#[test]
fn mask_transition_tid_ta_matches_0474_compositor_vectors() {
    use yu_test_support::evidence::{get, int, nested_u8};
    let evidence = evidence!("render_compositor_vectors_game.flat.tsv");
    let mask = [
        0u8, 0, 0, 255, 64, 64, 64, 255, 128, 128, 128, 255, 255, 255, 255, 255,
    ];
    let base = "r2_mask_transition_tid_ta";
    let mut names: Vec<String> = Vec::new();
    for (path, _) in &evidence {
        if let Some(rest) = path.strip_prefix(&format!("{base}.")) {
            if let Some((name, tail)) = rest.split_once('.') {
                if tail == "params.flag7e" && !names.iter().any(|n| n == name) {
                    names.push(name.to_string());
                }
            }
        }
    }
    assert_eq!(names.len(), 18);
    let mut checked = 0;
    for name in &names {
        let case = format!("{base}.{name}");
        let field = |key: &str| int(get(&evidence, &format!("{case}.params.{key}")));
        let (flag7e, sa, t, ta, la) = (
            field("flag7e") == 1,
            field("src_alpha") as u8,
            field("progress") as i16,
            field("softness") as i16,
            field("layer_a") as i16,
        );
        let want = nested_u8(get(&evidence, &format!("{case}.pixels")));
        let mut dst = Surface::new(4, 1, [20, 40, 60, 255]);
        let source = [220u8, 200, 180, sa].repeat(4);
        draw_image(
            &mut dst,
            ImageRef {
                width: 4,
                height: 1,
                rgba: &source,
            },
            0.0,
            0.0,
            4.0,
            1.0,
            la,
            BlendMode::Normal,
            FilterMode::Point,
            Some(TransitionMask {
                image: ImageRef {
                    width: 4,
                    height: 1,
                    rgba: &mask,
                },
                t,
                ta,
                layer_a: la,
                transform: yu_gfx::MaskTransform {
                    reverse: false,
                    flip_h: false,
                    flip_v: false,
                },
            }),
            flag7e,
        );
        assert_eq!(dst.rgba, want, "{name}");
        checked += 4;
    }
    assert_eq!(checked, 72);
}

#[test]
fn transition_mask_channel_reads_match_the_masked_jobs() {
    use yu_test_support::evidence::{get, nested_u8};
    let evidence = evidence!("p0_transition_mask_vectors.flat.tsv");
    let cases = [
        ("t64_ta64_a256", 64, 64, 256),
        ("t128_ta0_a256", 128, 0, 256),
        ("t128_ta64_a128", 128, 64, 128),
        ("t128_ta64_a256", 128, 64, 256),
        ("t128_ta128_a256", 128, 128, 256),
        ("t128_ta256_a256", 128, 256, 256),
        ("t192_ta64_a256", 192, 64, 256),
    ];
    let mask = [(0u8, 0u8, 255u8), (64, 0, 191), (128, 0, 127), (255, 0, 0)];
    let mut exact = 0;
    for (name, t, ta, la) in cases {
        let want: Vec<[u8; 4]> = nested_u8(get(
            &evidence,
            &format!("lut_and_polarity.samples.{name}.pixels_b_0_64_128_255"),
        ))
        .chunks(4)
        .map(|c| [c[0], c[1], c[2], c[3]])
        .collect();
        for (i, (b, g, r)) in mask.iter().enumerate() {
            let mut dst = Surface::new(1, 1, [60, 40, 20, 255]);
            let source = [180u8, 200, 220, 255];
            let mask_px = [*r, *g, *b, 255];
            draw_image(
                &mut dst,
                ImageRef {
                    width: 1,
                    height: 1,
                    rgba: &source,
                },
                0.0,
                0.0,
                1.0,
                1.0,
                la as i16,
                BlendMode::Normal,
                FilterMode::Point,
                Some(TransitionMask {
                    image: ImageRef {
                        width: 1,
                        height: 1,
                        rgba: &mask_px,
                    },
                    t: t as i16,
                    ta: ta as i16,
                    layer_a: la as i16,
                    transform: yu_gfx::MaskTransform {
                        reverse: false,
                        flip_h: false,
                        flip_v: false,
                    },
                }),
                false,
            );
            let got = [dst.rgba[2], dst.rgba[1], dst.rgba[0], dst.rgba[3]];
            let delta: Vec<i32> = (0..4)
                .map(|c| i32::from(got[c]) - i32::from(want[i][c]))
                .collect();
            if got == want[i] {
                exact += 1;
            } else {
                assert!(
                    delta[..3].iter().all(|d| d.abs() <= 1),
                    "{name} mask b={b}: {got:?} vs {:?} ({delta:?})",
                    want[i]
                );
            }
        }
    }
    assert!(exact >= 14, "most masked pixels are exact (exact={exact})");
}

#[test]
fn mask_kernel_notes_match_0474_compositor_vectors() {
    use yu_test_support::evidence::{get, int, nested_u8};
    let evidence = evidence!("render_compositor_vectors_game.flat.tsv");
    let base = "r2_mask_kernel_notes";
    let mut names: Vec<String> = Vec::new();
    for (path, _) in &evidence {
        if let Some(rest) = path.strip_prefix(&format!("{base}.")) {
            if let Some((name, tail)) = rest.split_once('.') {
                if tail == "params.flag7e" && !names.iter().any(|n| n == name) {
                    names.push(name.to_string());
                }
            }
        }
    }
    assert_eq!(names.len(), 5);
    let bgra = |p: [u8; 4]| [p[2], p[1], p[0], p[3]];
    let gradient = [
        [0u8, 0, 255, 255],
        [64, 0, 191, 255],
        [128, 0, 127, 255],
        [255, 0, 0, 255],
    ]
    .iter()
    .flat_map(|p| bgra(*p))
    .collect::<Vec<u8>>();
    let flat = [
        [0u8, 0, 0, 255],
        [64, 64, 64, 255],
        [128, 128, 128, 255],
        [255, 255, 255, 255],
    ]
    .iter()
    .flatten()
    .copied()
    .collect::<Vec<u8>>();
    for name in &names {
        let case = format!("{base}.{name}");
        let field = |key: &str| int(get(&evidence, &format!("{case}.params.{key}")));
        let (flag7e, sa, t, ta, la) = (
            field("flag7e") == 1,
            field("src_alpha") as u8,
            field("progress") as i16,
            field("softness") as i16,
            field("layer_a") as i16,
        );
        let dst_px = bgra(
            nested_u8(get(&evidence, &format!("{case}.params.dst")))[..4]
                .try_into()
                .unwrap(),
        );
        let want = nested_u8(get(&evidence, &format!("{case}.pixels")));
        let mask: &[u8] = if name.contains("gradient") {
            &gradient
        } else {
            &flat
        };
        let mut dst = Surface::new(4, 1, dst_px);
        let source = [180u8, 200, 220, sa].repeat(4);
        draw_image(
            &mut dst,
            ImageRef {
                width: 4,
                height: 1,
                rgba: &source,
            },
            0.0,
            0.0,
            4.0,
            1.0,
            la,
            BlendMode::Normal,
            FilterMode::Point,
            Some(TransitionMask {
                image: ImageRef {
                    width: 4,
                    height: 1,
                    rgba: mask,
                },
                t,
                ta,
                layer_a: la,
                transform: yu_gfx::MaskTransform {
                    reverse: false,
                    flip_h: false,
                    flip_v: false,
                },
            }),
            flag7e,
        );
        let got: Vec<u8> = dst
            .rgba
            .chunks_exact(4)
            .flat_map(|p| bgra(p.try_into().unwrap()))
            .collect();
        assert_eq!(got, want, "{name}");
    }
}

#[test]
fn odd_and_1d_surfaces_match_game_build_compositor_vectors() {
    use yu_test_support::evidence::{get, nested_u8};
    let evidence = evidence!("render_compositor_vectors_game.flat.tsv");
    for key in ["1x1", "1x3", "3x1", "3x3"] {
        let base = format!("r7_odd_and_1d_surfaces.{key}");
        let (w, h): (u32, u32) = {
            let (a, b) = key.split_once('x').unwrap();
            (a.parse().unwrap(), b.parse().unwrap())
        };
        let count = yu_test_support::evidence::int(get(&evidence, &format!("{base}.count")));
        let pixel0 = nested_u8(get(&evidence, &format!("{base}.pixel0")));
        let last = nested_u8(get(&evidence, &format!("{base}.pixel_last")));
        let mut dst = Surface::new(w, h, [0, 0, 0, 0]);
        let source = [110u8, 120, 130, 128].repeat(count as usize);
        draw_image(
            &mut dst,
            ImageRef {
                width: w,
                height: h,
                rgba: &[10u8, 20, 30, 255].repeat(count as usize),
            },
            0.0,
            0.0,
            f64::from(w),
            f64::from(h),
            256,
            BlendMode::Normal,
            FilterMode::Point,
            None,
            false,
        );
        draw_image(
            &mut dst,
            ImageRef {
                width: w,
                height: h,
                rgba: &source,
            },
            0.0,
            0.0,
            f64::from(w),
            f64::from(h),
            256,
            BlendMode::Normal,
            FilterMode::Point,
            None,
            true,
        );
        assert_eq!(&dst.rgba[..4], &pixel0[..], "{key} pixel 0");
        assert_eq!(
            &dst.rgba[dst.rgba.len() - 4..],
            &last[..],
            "{key} last pixel"
        );
    }
}

#[test]
fn draw_image_matches_game_build_compositor_rows() {
    let text = repo_str!("/reverse/evidence/cpu_blend_rows_game.tsv");
    let meta = repo_str!("/reverse/evidence/cpu_blend_rows_game.json");
    assert!(meta.contains("\"group\":[7,5]") && meta.contains("\"src\":[5,4,1,1]"));
    let mut cells: BTreeMap<(i32, i32, i32), Vec<Vec<i32>>> = BTreeMap::new();
    for line in text.lines().skip(1).filter(|line| !line.is_empty()) {
        let row: Vec<i32> = line.split('\t').map(|v| v.parse().unwrap()).collect();
        cells.entry((row[0], row[1], row[2])).or_default().push(row);
    }
    let mut checked = 0;
    for ((m, a, flag7e), rows) in &cells {
        let mode = BlendMode::from_code(i64::from(*m)).unwrap();
        let mut dst = Surface::new(7, 5, [0, 0, 0, 0]);
        let mut source = vec![0u8; 5 * 4 * 4];
        for row in rows {
            let (x, y) = (row[3] as u32, row[4] as u32);
            let swap = |v: &[i32]| [v[2] as u8, v[1] as u8, v[0] as u8, v[3] as u8];
            let d = swap(&row[5..9]);
            let s = swap(&row[9..13]);
            let idx = (((y * 7 + x) * 4) as usize)..(((y * 7 + x) * 4 + 4) as usize);
            dst.rgba[idx].copy_from_slice(&d);
            let sidx =
                (((y - 1) * 5 + (x - 1)) * 4) as usize..(((y - 1) * 5 + (x - 1)) * 4 + 4) as usize;
            source[sidx].copy_from_slice(&s);
        }
        draw_image(
            &mut dst,
            ImageRef {
                width: 5,
                height: 4,
                rgba: &source,
            },
            1.0,
            1.0,
            5.0,
            4.0,
            *a as i16,
            mode,
            FilterMode::Point,
            None,
            *flag7e == 1,
        );
        for row in rows {
            let (x, y) = (row[3] as u32, row[4] as u32);
            let want = [row[15] as u8, row[14] as u8, row[13] as u8, row[16] as u8];
            assert_eq!(dst.pixel(x, y).unwrap(), want, "rows {row:?}");
            checked += 1;
        }
    }
    assert_eq!(checked, 1200);
}

#[test]
fn blend_screen_keeps_the_gpu_fixed_function_contract() {
    let dst = [100, 150, 200, 255];
    assert_eq!(
        blend_pixel(dst, [255, 255, 255, 0], 255, 0, BlendMode::Screen),
        dst,
        "a lit quad with texture alpha=0 must not change the screen"
    );

    assert_eq!(
        blend_pixel(dst, [255, 255, 255, 128], 255, 128, BlendMode::Screen),
        [178, 203, 228, 255]
    );

    assert_eq!(
        blend_pixel(
            [0, 0, 0, 0],
            [255, 255, 255, 255],
            128,
            128,
            BlendMode::Screen
        ),
        [128, 128, 128, 128]
    );
    assert_eq!(
        blend_pixel(dst, [80, 120, 200, 255], 128, 128, BlendMode::Screen)[..3],
        [124, 175, 222]
    );
    assert_eq!(
        blend_pixel(dst, [80, 120, 200, 128], 128, 64, BlendMode::Screen)[..3],
        [112, 162, 211]
    );
}

#[test]
fn blend_multiply_and_exclusion_keep_the_gpu_fixed_function_contract() {
    assert_eq!(
        blend_pixel(
            [100, 100, 100, 255],
            [200, 200, 200, 255],
            128,
            128,
            BlendMode::Multiply
        ),
        [89, 89, 89, 128]
    );
    let dst = [100, 150, 200, 255];
    assert_eq!(
        blend_pixel(dst, [80, 120, 200, 255], 128, 128, BlendMode::Multiply)[..3],
        [65, 110, 178]
    );
    assert_eq!(
        blend_pixel(dst, [80, 120, 200, 128], 255, 128, BlendMode::Exclusion)[..3],
        [109, 139, 143]
    );
    assert_eq!(
        blend_pixel(dst, [80, 120, 200, 128], 128, 64, BlendMode::Exclusion)[..3],
        [104, 145, 172]
    );
}

#[test]
fn alpha_clamps_to_255() {
    assert_eq!(layer_alpha(256), 255);
    assert_eq!(layer_alpha(-3), 0);
    assert_eq!(layer_alpha(128), 128);
}

#[test]
fn point_sample_uses_pixel_centers() {
    let tex = Texture {
        width: 2,
        height: 1,
        rgba: vec![255, 0, 0, 255, 0, 255, 0, 255],
    };
    let image = ImageRef::from_texture(&tex);
    let sampled: Vec<u8> = (0..3)
        .map(|dx| sample(image, dx, 0, 3, 1, FilterMode::Point)[1])
        .collect();
    assert_eq!(sampled, vec![0, 255, 255]);
}

#[test]
fn copy_region_blit_places_crop_at_origin() {
    let src = Surface {
        width: 4,
        height: 2,
        rgba: vec![
            1, 0, 0, 255, 1, 0, 0, 255, 2, 0, 0, 255, 2, 0, 0, 255, 1, 0, 0, 255, 1, 0, 0, 255, 2,
            0, 0, 255, 2, 0, 0, 255,
        ],
    };
    let mut dst = Surface::new(4, 2, [0, 0, 0, 0]);
    blit(&src, &mut dst, 2, 0, 3, 1);
    assert_eq!(dst.pixel(0, 0), Some([2, 0, 0, 255]));
    assert_eq!(dst.pixel(1, 0), Some([2, 0, 0, 255]));
    assert_eq!(dst.pixel(2, 0), Some([0, 0, 0, 0]));
}

#[test]
fn shader_transition_bypasses_fixed_stage_reduction() {
    assert_eq!(
        blend_pixel(
            [100, 100, 100, 255],
            [200, 200, 200, 255],
            128,
            128,
            BlendMode::Subtract
        ),
        [61, 61, 61, 127]
    );
    assert_eq!(
        blend_pixel_shader(
            [100, 100, 100, 255],
            [200, 200, 200, 255],
            128,
            BlendMode::Subtract
        ),
        [22, 22, 22, 127]
    );
}

const BLEND_GRID: &[([u8; 4], [u8; 4], u8)] = &[
    ([0, 0, 0, 0], [0, 0, 0, 0], 0),
    ([0, 0, 0, 0], [0, 0, 0, 0], 255),
    ([255, 255, 255, 255], [255, 255, 255, 255], 255),
    ([255, 255, 255, 255], [255, 255, 255, 255], 128),
    ([0, 0, 0, 255], [255, 255, 255, 255], 128),
    ([10, 20, 30, 40], [50, 60, 70, 80], 0),
    ([10, 20, 30, 40], [50, 60, 70, 80], 128),
    ([10, 20, 30, 40], [50, 60, 70, 80], 255),
    ([100, 150, 200, 255], [200, 100, 50, 255], 128),
    ([100, 150, 200, 255], [200, 100, 50, 255], 64),
    ([37, 41, 43, 211], [13, 244, 99, 7], 192),
    ([128, 128, 128, 128], [200, 200, 200, 255], 128),
];

fn d3d9_equation_from_state(
    dst: [u8; 4],
    reduced_src: [u8; 3],
    src_alpha: u8,
    state: &yu_gfx::FixedPipelineState,
) -> [u8; 4] {
    let q = |v: f64| v.round().clamp(0.0, 255.0) as u8;
    let s: [f64; 4] = [
        f64::from(reduced_src[0]),
        f64::from(reduced_src[1]),
        f64::from(reduced_src[2]),
        f64::from(src_alpha),
    ];
    let d: [f64; 4] = dst.map(f64::from);

    let factor = |kind: yu_gfx::BlendFactor| -> [f64; 4] {
        match kind {
            yu_gfx::BlendFactor::Zero => [0.0; 4],
            yu_gfx::BlendFactor::One => [1.0; 4],
            yu_gfx::BlendFactor::SrcColor => s.map(|c| c / 255.0),
            yu_gfx::BlendFactor::InvSrcColor => s.map(|c| 1.0 - c / 255.0),
            yu_gfx::BlendFactor::SrcAlpha => [s[3] / 255.0; 4],
            yu_gfx::BlendFactor::InvSrcAlpha => [1.0 - s[3] / 255.0; 4],
            yu_gfx::BlendFactor::DestColor => d.map(|c| c / 255.0),
            yu_gfx::BlendFactor::InvDestColor => d.map(|c| 1.0 - c / 255.0),
        }
    };
    let fs = factor(state.src_blend);
    let fd = factor(state.dst_blend);
    let mut out = [0u8; 4];
    for i in 0..4 {
        let v = match state.blend_op {
            yu_gfx::BlendOp::Add => s[i] * fs[i] + d[i] * fd[i],
            yu_gfx::BlendOp::Subtract => s[i] * fs[i] - d[i] * fd[i],
            yu_gfx::BlendOp::RevSubtract => d[i] * fd[i] - s[i] * fs[i],
            yu_gfx::BlendOp::Min => s[i].min(d[i]),
            yu_gfx::BlendOp::Max => s[i].max(d[i]),
        };
        out[i] = q(v);
    }
    out
}

#[test]
fn blend_pixel_matches_generic_d3d9_equation_from_state_table() {
    for mode in BlendMode::ALL {
        assert_eq!(
            supported_blend(mode).is_some(),
            mode.fixed_state().is_some(),
            "mode {} executable set disagrees with the state table",
            mode.code()
        );
        let Some(state) = mode.fixed_state() else {
            continue;
        };
        for &(dst, src, layer_alpha) in BLEND_GRID {
            let src_alpha = mul255(src[3], layer_alpha);
            let got = blend_pixel(dst, src, layer_alpha, src_alpha, mode);
            let a = f64::from(src_alpha) / 255.0;
            let layer = f64::from(layer_alpha) / 255.0;
            let q = |v: f64| v.round().clamp(0.0, 255.0) as u8;
            let (s0, s1, s2) = stage_reduce(src, layer, a, mode);
            let reduced = [q(s0 * 255.0), q(s1 * 255.0), q(s2 * 255.0)];
            let expected = d3d9_equation_from_state(dst, reduced, src_alpha, &state);
            assert_eq!(
                got,
                expected,
                "mode {} dst={dst:?} src={src:?} A={layer_alpha}",
                mode.code()
            );
        }
    }
}
