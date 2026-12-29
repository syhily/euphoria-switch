use yu_gfx::surface::glyph::apply_meido;
use yu_test_support::evidence;
use yu_test_support::soft::imageop::apply_resize;
use yu_test_support::soft::imageop::apply_reverse;
use yu_test_support::soft::imageop::blend_transition;
use yu_test_support::soft::texture::Texture;

#[test]
fn cgact_matrix_vectors_match_the_handler() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::nested_u8;
    use yu_test_support::soft::imagefilters::apply_akarusa;
    use yu_test_support::soft::imagefilters::apply_saido;

    let evidence = evidence!("cgact_matrix_vectors.flat.tsv");
    let pixels = |rgba: &[u8]| -> Vec<[u8; 4]> { rgba.chunks_exact(4).map(|c| [c[0], c[1], c[2], c[3]]).collect() };
    let expected = |path: &str| -> Vec<[u8; 4]> {
        nested_u8(get(&evidence, path))
            .chunks(4)
            .map(|c| [c[2], c[1], c[0], c[3]])
            .collect()
    };
    let to_rgba = |bgra: &[[u8; 4]]| -> Vec<u8> { bgra.iter().flat_map(|px| [px[2], px[1], px[0], px[3]]).collect() };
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
        assert_eq!(pixels(&t.rgba), expected(&format!("{key}.state.pixels")), "{key}");
    }

    let size2 = |key: &str, src: &Texture, dw: u32, dh: u32, path: &str| {
        let out = yu_gfx::surface::scale::bilinear(
            src,
            yu_gfx::SizeU32 { width: dw, height: dh },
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
    let out = yu_gfx::surface::rotation::rotated(&src, 90);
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
    assert_eq!(pixels(&out.rgba), expected("transition_id_id2_target.target.pixels"));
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
    assert_eq!(get(&diff, "twins.cg_handler"), get(&check, "handlers.1.game"));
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
