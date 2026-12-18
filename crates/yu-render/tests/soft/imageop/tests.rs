use yu_gfx::surface::glyph::apply_meido;
use yu_gfx::ImageAction;
use yu_render::soft::imageop::*;
use yu_render::soft::texture::Texture;
use yu_test_support::evidence;

fn tex(w: u32, h: u32, px: [u8; 4]) -> Texture {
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

#[test]
fn rectpaint_sets_rgb_and_forces_opaque_alpha() {
    let mut t = tex(1, 1, [10, 20, 30, 0]);
    apply_rect_paint(&mut t, ImageAction::RectPaint, 0x00112233, None).unwrap();

    assert_eq!(t.pixel(0, 0), Some([0x11, 0x22, 0x33, 0xff]));
}

#[test]
fn rectpaint2_changes_only_alpha() {
    let mut t = tex(1, 1, [10, 20, 30, 255]);
    apply_rect_paint(&mut t, ImageAction::RectPaint2, 0x80, None).unwrap();
    assert_eq!(t.pixel(0, 0), Some([10, 20, 30, 0x80]));
}

#[test]
fn rectpaint3_writes_argb() {
    let mut t = tex(1, 1, [0, 0, 0, 0]);
    apply_rect_paint(&mut t, ImageAction::RectPaint3, 0x8040c020, None).unwrap();
    assert_eq!(t.pixel(0, 0), Some([0x40, 0xc0, 0x20, 0x80]));
}

#[test]
fn rectpaint_region_is_inclusive_and_clipped() {
    let mut t = tex(4, 4, [0, 0, 0, 255]);
    apply_rect_paint(
        &mut t,
        ImageAction::RectPaint3,
        0xff00ff00,
        Some((1, 1, 2, 2)),
    )
    .unwrap();
    assert_eq!(t.pixel(0, 0), Some([0, 0, 0, 255]));
    assert_eq!(t.pixel(1, 1), Some([0, 255, 0, 255]));
    assert_eq!(t.pixel(2, 2), Some([0, 255, 0, 255]));
    assert_eq!(t.pixel(3, 3), Some([0, 0, 0, 255]));

    let mut t = tex(2, 2, [0, 0, 0, 255]);
    apply_rect_paint(
        &mut t,
        ImageAction::RectPaint3,
        0xffff0000,
        Some((-5, -5, 99, 99)),
    )
    .unwrap();
    assert_eq!(t.pixel(0, 0), Some([255, 0, 0, 255]));
    assert_eq!(t.pixel(1, 1), Some([255, 0, 0, 255]));
}

#[test]
fn boundary_vectors_match_the_handlers() {
    use yu_test_support::evidence::{get, ints, nested_u8};
    let evidence = evidence!("render_boundary_vectors.flat.tsv");
    let pixels = |rgba: &[u8]| -> Vec<[u8; 4]> {
        rgba.chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect()
    };
    let expected = |path: &str| -> Vec<[u8; 4]> {
        nested_u8(get(&evidence, path))
            .chunks(4)
            .map(|c| [c[2], c[1], c[0], c[3]])
            .collect()
    };
    let ramp = |w: usize, h: usize| -> Texture {
        Texture {
            width: w as u32,
            height: h as u32,
            rgba: (0..w * h)
                .flat_map(|i| [20 + i as u8, 10 + i as u8, i as u8, 200 + i as u8])
                .collect(),
        }
    };
    for key in [
        "resize_-1_-1_-1_-1",
        "resize_-1_0_-1_0",
        "resize_1_-1_1_-1",
        "resize_2_-2_0_0",
    ] {
        let d = ints(get(&evidence, &format!("{key}.deltas")));
        let mut t = ramp(3, 3);
        apply_resize(&mut t, d[0], d[2], d[1], d[3]).unwrap();
        assert_eq!(
            (u64::from(t.width), u64::from(t.height)),
            (
                get(&evidence, &format!("{key}.state.w")).parse().unwrap(),
                get(&evidence, &format!("{key}.state.h")).parse().unwrap()
            ),
            "{key}"
        );
        assert_eq!(
            pixels(&t.rgba),
            expected(&format!("{key}.state.pixels")),
            "{key}"
        );
    }
    for (key, sw, sh, dw, dh) in [
        ("size2_1x1_to_2x2", 1, 1, 2, 2),
        ("size2_2x2_to_1x1", 2, 2, 1, 1),
        ("size2_2x2_to_2x2", 2, 2, 2, 2),
        ("size2_1x1_to_1x1", 1, 1, 1, 1),
    ] {
        let src = ramp(sw, sh);
        let out = yu_gfx::surface::scale::bilinear(
            &src,
            yu_gfx::SizeU32 {
                width: dw,
                height: dh,
            },
            [0, 0, sw as i64 - 1, sh as i64 - 1],
            yu_gfx::surface::scale::ScaleProfile::Modern,
        );
        assert_eq!(out.len(), dw as usize * dh as usize * 4, "{key}");
        assert_eq!(
            pixels(&out),
            expected(&format!("{key}.state.pixels")),
            "{key}"
        );
    }
    for (key, action) in [
        ("rectpaint52_2_2_9_9_set020304", ImageAction::RectPaint),
        ("rectpaint52_-1_-1_2_2_set020304", ImageAction::RectPaint),
        ("rectpaint53_2_2_9_9_set000080", ImageAction::RectPaint2),
        ("rectpaint53_2_2_1_1_set000080", ImageAction::RectPaint2),
        ("rectpaint54_-1_-1_2_2_set020304", ImageAction::RectPaint3),
        ("rectpaint53_0_0_3_3_set0000ff", ImageAction::RectPaint2),
    ] {
        let fields: Vec<&str> = key.split('_').collect();
        let region: Vec<i64> = fields[1..5].iter().map(|v| v.parse().unwrap()).collect();
        let set = i64::from_str_radix(fields[5].trim_start_matches("set"), 16).unwrap();
        let mut t = ramp(4, 4);
        let before = t.rgba.clone();
        apply_rect_paint(
            &mut t,
            action,
            set,
            Some((region[0], region[1], region[2], region[3])),
        )
        .unwrap();
        let changed: Vec<i64> = t
            .rgba
            .chunks_exact(4)
            .zip(before.chunks_exact(4))
            .enumerate()
            .filter(|(_, (a, b))| a != b)
            .map(|(i, _)| i as i64)
            .collect();
        assert_eq!(
            changed,
            ints(get(&evidence, &format!("{key}.changed"))),
            "{key}"
        );
    }
    for (key, angle) in [
        ("rotation_90_non_square", 90),
        ("rotation_180_non_square", 180),
        ("rotation_270_non_square", 270),
    ] {
        let src = ramp(2, 3);
        let out = yu_gfx::surface::rotation::apply_new(&src, angle);
        assert_eq!(
            (out.width, out.height),
            (2, 3),
            "{key}: the canvas size is kept"
        );
        assert_eq!(
            pixels(&out.rgba),
            expected(&format!("{key}.state.pixels")),
            "{key}"
        );
    }
}

#[test]
fn cgact_matrix_vectors_match_the_handler() {
    use yu_render::soft::imagefilters::{apply_akarusa, apply_saido};
    use yu_test_support::evidence::{get, int, nested_u8};
    let evidence = evidence!("cgact_matrix_vectors.flat.tsv");
    let pixels = |rgba: &[u8]| -> Vec<[u8; 4]> {
        rgba.chunks_exact(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect()
    };
    let expected = |path: &str| -> Vec<[u8; 4]> {
        nested_u8(get(&evidence, path))
            .chunks(4)
            .map(|c| [c[2], c[1], c[0], c[3]])
            .collect()
    };
    let to_rgba = |bgra: &[[u8; 4]]| -> Vec<u8> {
        bgra.iter()
            .flat_map(|px| [px[2], px[1], px[0], px[3]])
            .collect()
    };
    let ramp = |w: usize, h: usize| -> Texture {
        Texture {
            width: w as u32,
            height: h as u32,
            rgba: (0..w * h)
                .flat_map(|i| [20 + i as u8, 10 + i as u8, i as u8, 200 + i as u8])
                .collect(),
        }
    };

    for (key, deltas) in [
        ("resize_expand_all_sides", [1, 1, 1, 1]),
        ("resize_left_crop_shift", [-1, 1, 0, 0]),
        ("resize_top_crop_shift", [0, 0, -1, 1]),
        ("resize_right_crop_bottom_expand", [0, -1, 0, 1]),
        ("resize_diagonal_shift", [-1, 1, -1, 1]),
    ] {
        let mut t = if key == "resize_expand_all_sides" {
            Texture {
                width: 2,
                height: 2,
                rgba: vec![1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255],
            }
        } else {
            ramp(4, 4)
        };
        apply_resize(&mut t, deltas[0], deltas[2], deltas[1], deltas[3]).unwrap();
        assert_eq!(
            (u64::from(t.width), u64::from(t.height)),
            (
                get(&evidence, &format!("{key}.state.w")).parse().unwrap(),
                get(&evidence, &format!("{key}.state.h")).parse().unwrap()
            ),
            "{key}"
        );
        assert_eq!(
            pixels(&t.rgba),
            expected(&format!("{key}.state.pixels")),
            "{key}"
        );
    }

    let size2 = |key: &str, src: &Texture, dw: u32, dh: u32, path: &str| {
        let out = yu_gfx::surface::scale::bilinear(
            src,
            yu_gfx::SizeU32 {
                width: dw,
                height: dh,
            },
            [0, 0, i64::from(src.width) - 1, i64::from(src.height) - 1],
            yu_gfx::surface::scale::ScaleProfile::Legacy,
        );
        assert_eq!(pixels(&out), expected(path), "{key}");
    };
    size2(
        "size2_self",
        &Texture {
            width: 2,
            height: 2,
            rgba: vec![1, 1, 1, 255, 2, 2, 2, 255, 3, 3, 3, 255, 4, 4, 4, 255],
        },
        4,
        4,
        "size2_self.state.pixels",
    );
    size2(
        "size2_remalloc_reuse",
        &ramp(4, 4),
        2,
        2,
        "size2_remalloc_reuse.B.pixels",
    );

    let src = Texture {
        width: 3,
        height: 3,
        rgba: to_rgba(&[
            [1, 11, 21, 31],
            [2, 12, 22, 32],
            [3, 13, 23, 33],
            [4, 14, 24, 34],
            [5, 15, 25, 35],
            [6, 16, 26, 36],
            [7, 17, 27, 37],
            [8, 18, 28, 38],
            [9, 19, 29, 39],
        ]),
    };
    let out = yu_gfx::surface::rotation::apply_new(&src, 90);
    assert_eq!((out.width, out.height), (3, 3));
    assert_eq!(pixels(&out.rgba), expected("rotation_90.state.pixels"));

    let tone = [10u8, 100, 250, 7];
    let mut t = Texture {
        width: 2,
        height: 2,
        rgba: to_rgba(&[tone; 4]),
    };
    apply_meido(&mut t, 0x0080_8080);
    assert_eq!(pixels(&t.rgba), expected("meido_neutral.state.pixels"));
    let mut t = Texture {
        width: 2,
        height: 2,
        rgba: to_rgba(&[tone; 4]),
    };
    apply_saido(&mut t, 32);
    assert_eq!(pixels(&t.rgba), expected("saido_32.state.pixels"));
    let mut t = Texture {
        width: 2,
        height: 2,
        rgba: to_rgba(&[tone; 4]),
    };
    apply_akarusa(&mut t, 200);
    assert_eq!(pixels(&t.rgba), expected("akarusa_200.state.pixels"));
    let mut t = Texture {
        width: 2,
        height: 2,
        rgba: to_rgba(&[tone; 4]),
    };
    apply_reverse(&mut t);
    assert_eq!(pixels(&t.rgba), expected("reverse.state.pixels"));

    let black = [0u8, 0, 0, 255];
    let white = [255u8, 255, 255, 255];
    for set in [63, 127, 200] {
        let out = blend_transition(
            &Texture {
                width: 2,
                height: 2,
                rgba: black.repeat(4),
            },
            &Texture {
                width: 2,
                height: 2,
                rgba: white.repeat(4),
            },
            set,
            Some((2, 2)),
        );
        assert_eq!(
            i64::from(out.rgba[0]),
            int(get(
                &evidence,
                &format!("transition_factor_branches.set_to_output.{set}")
            )),
            "SET={set}"
        );
    }
    let out = blend_transition(
        &Texture {
            width: 2,
            height: 2,
            rgba: to_rgba(&[[0, 0, 255, 255]; 4]),
        },
        &Texture {
            width: 2,
            height: 2,
            rgba: to_rgba(&[[255, 0, 0, 255]; 4]),
        },
        127,
        Some((2, 2)),
    );
    assert_eq!(
        pixels(&out.rgba),
        expected("transition_id_id2_target.target.pixels")
    );
    assert_eq!(
        get(&evidence, "transition_missing_target_faults.fault").trim_matches('"'),
        "Invalid memory read (UC_ERR_READ_UNMAPPED)",
        "ID3 must already exist"
    );
}

#[test]
fn cgact_matrix_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("cgact_matrix_vectors.flat.tsv");
    let game = evidence!("cgact_matrix_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    let mut compared = 0;
    for (path, value) in &sdk {
        compared += 1;
        assert_eq!(get(&game, path), value, "{path}");
    }
    assert!(compared > 250, "{compared}");
    let diff = evidence!("cgact_matrix_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "41");
    assert_eq!(get(&diff, "compared_cases"), "41");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(
        get(&diff, "twins.cg_handler"),
        get(&check, "handlers.1.game")
    );
    assert_eq!(get(&diff, "twins.size"), get(&check, "code.size.generated"));
}

#[test]
fn reachability_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("reachability_vectors.flat.tsv");
    let game = evidence!("reachability_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("reachability_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "10");
}

#[test]
fn reachability_vectors_match_the_kernels() {
    use yu_render::soft::imagefilters::apply_saido;
    use yu_test_support::evidence::{get, nested_u8};
    let evidence = evidence!("reachability_vectors.flat.tsv");
    let to_rgba = |bgra: &[u8]| -> Vec<u8> {
        bgra.chunks_exact(4)
            .flat_map(|px| [px[2], px[1], px[0], px[3]])
            .collect()
    };
    let source = nested_u8(get(&evidence, "saido_kernel_32.input"));
    for set in [32, 128, 200] {
        assert_eq!(
            nested_u8(get(&evidence, &format!("saido_kernel_{set}.input"))),
            source
        );
        let mut t = Texture {
            width: 2,
            height: 2,
            rgba: to_rgba(&source),
        };
        apply_saido(&mut t, set);
        assert_eq!(
            t.rgba,
            to_rgba(&nested_u8(get(
                &evidence,
                &format!("saido_kernel_{set}.output")
            ))),
            "SAIDO {set}"
        );
        assert_eq!(
            get(&evidence, &format!("saido_kernel_{set}.matches_reference")),
            "true"
        );
    }
    for (angle, key) in [
        (0, "0"),
        (360, "360"),
        (180, "180"),
        (45, "45"),
        (90, "90"),
        (270, "270"),
    ] {
        let src = Texture {
            width: 2,
            height: 2,
            rgba: to_rgba(&source),
        };
        let out = yu_gfx::surface::rotation::apply_new(&src, angle);
        assert_eq!(
            out.rgba,
            to_rgba(&nested_u8(get(
                &evidence,
                &format!("rotation_kernel_{key}.pixels")
            ))),
            "ROTATION {angle}"
        );
        if angle == 0 || angle == 360 {
            assert_eq!(
                get(&evidence, &format!("rotation_kernel_{key}.equals_source")),
                "true"
            );
        }
    }
    let list = |path: &str| -> Vec<i64> {
        get(&evidence, path)
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|v| v.trim().parse().unwrap())
            .collect()
    };
    assert_eq!(list("summary.saido_distinct_sets"), vec![32, 128, 200]);
    assert_eq!(list("summary.rotation_identity_angles"), vec![0, 360]);
    assert_eq!(list("summary.rotation_reverse_angles"), vec![180]);
}
