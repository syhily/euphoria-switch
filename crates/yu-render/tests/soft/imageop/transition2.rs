use yu_test_support::evidence;
use yu_test_support::soft::imageop::Transition2Params;
use yu_test_support::soft::imageop::transition2_into;
use yu_test_support::soft::imageop::transition2_weight_table;
use yu_test_support::soft::texture::Texture;

use crate::imageop::support::tex;
use crate::support::solid;

#[test]
fn transition2_sweeps_match_the_kernel_on_both_builds() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::ints;

    let a = [200u8, 100, 50, 255];
    let b = [50u8, 60, 70, 255];
    let px = |path: String, ev: &[(String, String)]| -> [u8; 4] {
        let v = ints(get(ev, &path));
        [v[0] as u8, v[1] as u8, v[2] as u8, v[3] as u8]
    };
    let rgba = |bgra: [u8; 4]| [bgra[2], bgra[1], bgra[0], bgra[3]];
    let run = |set: i64, set2: i64, a: [u8; 4], b: [u8; 4], mask: u8| -> [u8; 4] {
        let out = transition2_into(
            tex(2, 2, [9, 9, 9, 255]),
            &tex(2, 2, rgba(a)),
            &tex(2, 2, rgba(b)),
            &tex(2, 2, rgba([mask, 0, 0, 255])),
            Transition2Params {
                dx: 0,
                dy: 0,
                set,
                set2,
            },
        );
        rgba([out.rgba[0], out.rgba[1], out.rgba[2], out.rgba[3]])
    };
    let lut_indices = [0usize, 1, 2, 3, 63, 127, 199, 255];
    let check = |ev: &[(String, String)]| {
        assert_eq!(get(ev, "roles.result_layer"), "\"ID4\"");
        assert_eq!(get(ev, "roles.flag_set"), "true");
        assert_eq!(get(ev, "roles.id4_alpha_ignored"), "true");
        assert_eq!(get(ev, "roles.set2_0_equals_absent"), "true");
        assert_eq!(get(ev, "grid_model"), "\"exact\"");
        let has = |path: String| ev.iter().any(|(k, _)| *k == path);
        let mut luts = 0;
        while has(format!("lut.{luts}.set")) {
            let set: i64 = get(ev, &format!("lut.{luts}.set")).parse().unwrap();
            let set2: i64 = get(ev, &format!("lut.{luts}.set2")).parse().unwrap();
            let f = 256i32.wrapping_sub((set as i32).min(255));
            let table = transition2_weight_table(f, set2 as i32);
            let want = ints(get(ev, &format!("lut.{luts}.entries")));
            for (i, w) in lut_indices.into_iter().zip(want) {
                assert_eq!(table[i], w as i32, "lut {set}/{set2} T[{i}]");
            }
            luts += 1;
        }
        assert_eq!(luts, 8);
        let mut grid = 0;
        while has(format!("grid.{grid}.set")) {
            let base = format!("grid.{grid}");
            let set: i64 = get(ev, &format!("{base}.set")).parse().unwrap();
            let set2: i64 = if get(ev, &format!("{base}.set2")) == "null" {
                0
            } else {
                get(ev, &format!("{base}.set2")).parse().unwrap()
            };
            let mask: u8 = get(ev, &format!("{base}.mask")).parse().unwrap();
            let av = ints(get(ev, &format!("{base}.a")));
            let bv = ints(get(ev, &format!("{base}.b")));
            let a_ = [av[0] as u8, av[1] as u8, av[2] as u8, av[3] as u8];
            let b_ = [bv[0] as u8, bv[1] as u8, bv[2] as u8, bv[3] as u8];
            assert_eq!(px(format!("{base}.out"), ev), run(set, set2, a_, b_, mask), "{base}");
            grid += 1;
        }
        assert_eq!(grid, 1440);
        for set in [0, 1, 2, 32, 64, 128, 200, 254, 255, 256, 300] {
            assert_eq!(px(format!("set_sweep.{set}"), ev), run(set, 0, a, b, 128), "SET={set}");
        }
        for set2 in [0, 1, 32, 64, 128, 200, 255, 256] {
            assert_eq!(
                px(format!("set2_sweep.{set2}"), ev),
                run(64, set2, a, b, 128),
                "SET2={set2}"
            );
        }
        for mask in [0, 1, 32, 64, 127, 128, 200, 255] {
            assert_eq!(
                px(format!("mask_sweep.{mask}"), ev),
                run(64, 128, a, b, mask as u8),
                "mask={mask}"
            );
        }
    };
    check(&evidence!("p0_transition2_vectors.flat.tsv"));
    let game = evidence!("p0_transition2_vectors_game.flat.tsv");
    check(&game);
    let diff = evidence!("p0_transition2_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "7");
    assert_eq!(get(&diff, "compared_cases"), "7");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(
        get(&diff, "twins.kernel"),
        get(&check, "paired.transition2_kernel.game")
    );
    assert_eq!(get(&diff, "twins.builder"), get(&check, "paired.transition2_lut.game"));
    let normalized = evidence!("sdk_game_map_normalized.flat.tsv");
    assert_eq!(
        get(&diff, "twins.table"),
        get(&normalized, "0x436860.operands.0x767060")
    );
}

#[test]
fn transition2_pads_narrow_b_and_mask_with_zero() {
    let base = solid(2, 1, [9, 9, 9, 255]);
    let from = solid(3, 1, [100, 110, 120, 255]);

    let to = Texture {
        width: 1,
        height: 2,
        rgba: vec![10, 20, 30, 255, 200, 250, 240, 255],
    };
    let mask = Texture {
        width: 1,
        height: 2,
        rgba: vec![0, 0, 255, 255, 0, 0, 255, 255],
    };

    let out = transition2_into(
        base,
        &from,
        &to,
        &mask,
        Transition2Params {
            dx: -1,
            dy: 0,
            set: 255,
            set2: 0,
        },
    );
    assert_eq!(
        &out.rgba[0..4],
        &[0, 0, 0, 0],
        "out-of-bounds B reads zero; the second row must not be read"
    );
    assert_eq!(&out.rgba[4..8], &[0, 0, 0, 0], "source x=2 is likewise out of bounds");
}
