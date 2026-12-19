use yu_test_support::evidence;
use yu_test_support::evidence::get;
use yu_test_support::evidence::int;
use yu_test_support::evidence::nested_u8;

#[test]
fn empty_canvas_vectors_are_engine_job_0x65_on_both_builds() {
    let sdk = evidence!("empty_canvas_flag_vectors.flat.tsv");
    let game = evidence!("empty_canvas_flag_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        if !path.starts_with("aware_flag_") {
            assert_eq!(get(&game, path), value, "{path}");
        }
    }
    let diff = evidence!("empty_canvas_flag_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "3");
    assert_eq!(get(&diff, "differing_leaves"), "2");
    assert_eq!(get(&diff, "leaves.0.path"), "\"aware_flag_a256.pixels\"");
    assert_eq!(get(&diff, "leaves.1.path"), "\"aware_flag_a128.pixels\"");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.cg"), get(&check, "handlers.1.game"));
    for (case, alpha, rest) in [
        ("engine_flag_a256", 256, [0, 0, 0, 255]),
        ("engine_flag_a128", 128, [0, 128, 0, 255]),
    ] {
        let base = format!("{case}.");
        assert_eq!(int(get(&sdk, &format!("{base}flag7e"))), 0, "{case}: flag clear");
        assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_wh"))), [2, 2]);
        assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_0_0"))), [128, 128, 128, 0]);
        assert_eq!(nested_u8(get(&sdk, &format!("{base}canvas_other"))), [0, 0, 0, 255]);
        let jobs = get(&sdk, &format!("{base}jobs"));
        assert!(jobs.contains(&format!("[\"0x65\",0,{alpha},\"L\"]")), "{case}: {jobs}");
        let pixels = nested_u8(get(&sdk, &format!("{base}pixels")));
        let want = if alpha == 256 {
            [128, 128, 128, 0]
        } else {
            [64, 192, 64, 128]
        };
        assert_eq!(pixels[0..4], want, "{case}: pixel (0,0)");
        assert_eq!(pixels[4..8], rest, "{case}: pixel (1,0)");
    }
    assert!(get(&sdk, "aware_flag_a256.jobs").contains("\"0x67\""));
    assert_eq!(nested_u8(get(&sdk, "aware_flag_a256.pixels"))[0..4], [0, 254, 0, 254]);
    assert_eq!(nested_u8(get(&game, "aware_flag_a256.pixels"))[0..4], [0, 255, 0, 255]);
}
