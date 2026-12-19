use yu_test_support::evidence;
use yu_vm::vm::handlers::media_info::math3d::math3d_project;

fn sample(fill: impl Fn(&mut [f64])) -> Vec<f64> {
    let mut f = vec![0.0; 40];
    f[3] = 0.0;
    f[4] = 0.0;
    f[5] = 0.0;
    f[6] = 0.0;
    f[7] = 0.0;
    f[8] = 200.0;
    f[9] = 400.0;
    f[10] = 300.0;
    f[13] = 0.0;
    f[14] = 0.0;
    f[15] = 200.0;
    f[16] = 100.0;
    f[17] = 100.0;
    f[18] = 0.0;
    f[19] = 0.0;
    f[20] = 100.0;
    f[21] = 100.0;
    f[27] = 200.0;
    fill(&mut f);
    f
}

#[test]
fn background_is_centered_and_unscaled() {
    let f = sample(|_| {});
    let (x, y, zx, zy) = math3d_project(yu_vm::vm::handlers::media_info::math3d::Math3dProjection {
        lno: 2,
        lbg: 2,
        parent: 0,
        wsx: 800.0,
        wsy: 600.0,
        tip: 0,
        pos_scale: 1.0,
        f: &|n| f[n as usize],
    });
    assert_eq!((x, y), (0.0, 0.0));
    assert_eq!((zx, zy), (100.0, 100.0));
}

#[test]
fn sprite_uses_layer_offset_center_and_zoom() {
    let f = sample(|f| {
        f[13] = 100.0;

        f[14] = 50.0;

        f[18] = 200.0;

        f[19] = 150.0;
    });
    let (x, y, zx, zy) = math3d_project(yu_vm::vm::handlers::media_info::math3d::Math3dProjection {
        lno: 6,
        lbg: 2,
        parent: 0,
        wsx: 800.0,
        wsy: 600.0,
        tip: 0,
        pos_scale: 1.0,
        f: &|n| f[n as usize],
    });

    assert_eq!((x, y), (300.0, 200.0));
    assert_eq!((zx, zy), (100.0, 100.0));
}

#[test]
fn tip_branch_skips_perspective() {
    let f = sample(|f| {
        f[13] = 10.0;
        f[14] = 20.0;
        f[18] = 200.0;
        f[19] = 150.0;
    });
    let (x, y, zx, zy) = math3d_project(yu_vm::vm::handlers::media_info::math3d::Math3dProjection {
        lno: 6,
        lbg: 2,
        parent: 0,
        wsx: 800.0,
        wsy: 600.0,
        tip: 1,
        pos_scale: 1.0,
        f: &|n| f[n as usize],
    });
    assert_eq!((x, y), (10.0 - 200.0, 20.0 - 150.0));
    assert_eq!((zx, zy), (100.0, 100.0));
}

#[test]
fn game_build_math3d_difference_is_the_1_28_position_scale() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("p1_word_font_math_win_vectors.flat.tsv");
    let game = evidence!("p1_word_font_math_win_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    let mut differing = Vec::new();
    for (path, value) in &sdk {
        if get(&game, path) != value {
            differing.push(path.clone());
        }
    }
    assert_eq!(differing, ["p1_4_math_and_math3d.math3d_out_31_34"]);
    let diff = evidence!("p1_word_font_math_win_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "1");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for (twin, cmd) in [
        ("word", "90"),
        ("fontinfo", "22"),
        ("math", "46"),
        ("math3d", "47"),
        ("windowinfo", "89"),
    ] {
        assert_eq!(
            get(&diff, &format!("twins.{twin}")),
            get(&check, &format!("handlers.{cmd}.game"))
        );
    }
    let f = {
        let mut f = vec![0.0; 40];
        f[3] = 100.0;
        f[10] = 100.0;
        f[11] = 50.0;
        f[16] = 100.0;
        f[17] = 100.0;
        f[20] = 100.0;
        f[21] = 100.0;
        f
    };
    let project = |scale: f64| {
        let (x, y, zx, zy) = math3d_project(yu_vm::vm::handlers::media_info::math3d::Math3dProjection {
            lno: 1,
            lbg: 2,
            parent: 0,
            wsx: 1024.0,
            wsy: 768.0,
            tip: 0,
            pos_scale: scale,
            f: &|n| f[n as usize],
        });
        [x, y, zx, zy].map(|v| (v * 1e6).round() / 1e6)
    };
    let evidence =
        |rows: &[(String, String)], path: &str| -> Vec<f64> { yu_test_support::evidence::floats(get(rows, path)) };
    assert_eq!(evidence(&sdk, "p1_4_math_and_math3d.math3d_out_31_34"), project(1.0));
    assert_eq!(evidence(&game, "p1_4_math_and_math3d.math3d_out_31_34"), project(1.28));
}

#[test]
fn hd_build_scales_positions_by_1_28() {
    let f = sample(|f| {
        f[13] = 400.0;
        f[14] = 300.0;
        f[18] = 512.0;
        f[19] = 384.0;
    });
    let (x, y, zx, zy) = math3d_project(yu_vm::vm::handlers::media_info::math3d::Math3dProjection {
        lno: 1,
        lbg: 2,
        parent: 0,
        wsx: 1024.0,
        wsy: 768.0,
        tip: 1,
        pos_scale: 1.28,
        f: &|n| f[n as usize],
    });
    assert!((x - 0.0).abs() < 1e-9, "x={x}");
    assert!((y - 0.0).abs() < 1e-9, "y={y}");
    assert_eq!((zx, zy), (100.0, 100.0));
}

#[test]
fn font_slot_and_text_output_mode_match_both_builds() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("font_slot_vectors.flat.tsv");
    let game = evidence!("font_slot_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    assert_eq!(get(&sdk, "bno3_colors.ret"), "0");
    assert_eq!(get(&sdk, "bno3_colors.errors"), "[]");
    assert!(
        !sdk.iter().any(|(path, _)| path.starts_with("bno3_colors.gdi_calls")),
        "no GDI call without a face"
    );
    for case in ["bno2_face0_24", "bno1_face0_12", "bno2_bold_antialiasing"] {
        assert_eq!(get(&sdk, &format!("{case}.ret")), "4294967295", "{case}");
        assert_eq!(
            get(&sdk, &format!("{case}.errors")),
            r#"[["0x45cb10",101010]]"#,
            "{case}"
        );
    }
    assert_eq!(get(&sdk, "no2_missing_face.ret"), "4294967295");
    assert_eq!(get(&sdk, "no2_missing_face.errors"), r#"[["0x45cb10",101240]]"#);
    for case in ["text_outputmode_0", "text_outputmode_1", "text_outputmode_2"] {
        assert_eq!(get(&sdk, &format!("{case}.command")), "\"TEXT\"");
        assert_eq!(get(&sdk, &format!("{case}.ret")), "0", "{case}");
        assert_eq!(get(&sdk, &format!("{case}.errors")), "[]", "{case}");
    }
    assert_eq!(get(&sdk, "cg_id_mipmap_tex.ret"), "0");
    assert_eq!(get(&sdk, "cg_id_mipmap_tex.errors"), "[]");
    let diff = evidence!("font_slot_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "9");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.font"), get(&check, "handlers.21.game"));
    assert_eq!(get(&diff, "twins.text"), get(&check, "handlers.80.game"));
    assert_eq!(get(&diff, "twins.cg"), get(&check, "handlers.1.game"));
}
