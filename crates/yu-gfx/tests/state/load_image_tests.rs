use std::sync::Arc;

use yu_gfx::layer::SizeU32;
use yu_test_support::evidence;

use super::alpha_zero_leaf_tests::add;
use super::alpha_zero_leaf_tests::state;

#[test]
fn load_image_layer_matches_0474_vectors() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;
    use yu_test_support::evidence::nested_u8;
    let evidence = evidence!("load_command_vectors.flat.tsv");
    assert_eq!(int(get(&evidence, "image_load.return")), 0);
    let size = nested_u8(get(&evidence, "image_load.size"));
    let pixels = nested_u8(get(&evidence, "image_load.pixels"));
    assert_eq!(pixels.len(), 16, "a 2x2 BGRA image");
    let mut state = state();
    let a = add(&mut state, "A", 256, 0);
    let b = add(&mut state, "B", 256, 1);
    {
        let la = Arc::make_mut(&mut state.nodes.get_mut(&a).expect("A").layer);
        la.set_pending_alpha(128, false);
        la.set_pending_visible(false);
        let lb = Arc::make_mut(&mut state.nodes.get_mut(&b).expect("B").layer);
        lb.fill = Some([5, 6, 7, 8]);
    }
    let before_b = (*state.nodes[&b].layer).clone();
    assert!(state.set_layer_asset(
        &a,
        b"load:x.sd:0:A".to_vec(),
        SizeU32 {
            width: u32::try_from(size[0]).unwrap(),
            height: u32::try_from(size[1]).unwrap(),
        },
    ));
    let la = &state.nodes[&a].layer;
    assert_eq!(
        la.image_size(),
        Some(SizeU32 {
            width: u32::try_from(size[0]).unwrap(),
            height: u32::try_from(size[1]).unwrap(),
        })
    );
    assert_eq!(ints(get(&evidence, "image_load.size")), vec![2, 2]);
    assert_eq!(i64::from(la.visible), int(get(&evidence, "image_load.live_e")));
    assert_eq!(i64::from(la.alpha), int(get(&evidence, "image_load.live_a")));
    assert_eq!(
        i64::from(la.pending_visible_dirty),
        int(get(&evidence, "image_load.pending_e_flag"))
    );
    assert_eq!(
        i64::from(la.pending_alpha_dirty),
        int(get(&evidence, "image_load.pending_a_flag"))
    );
    assert_eq!(get(&evidence, "image_load.saved_header_e_a_ignored"), "true");
    assert_eq!(get(&evidence, "image_load.other_layer_unchanged"), "true");
    assert_eq!(before_b, *state.nodes[&b].layer, "layer B untouched");
    let base = "image_load.unchanged_runtime_state";
    for (key, value) in [
        ("pc", 256),
        ("if_depth", 3),
        ("loop_depth", 4),
        ("gosub_depth", 2),
        ("wait_frames", 9),
        ("wait_deadline", 1234),
        ("text_68", 7),
        ("keylast", 65),
        ("mouselast", 1),
        ("menu_code", 99),
    ] {
        assert_eq!(int(get(&evidence, &format!("{base}.{key}"))), value);
        assert_eq!(
            int(get(&evidence, &format!("variable_load.unchanged_runtime_state.{key}"))),
            value
        );
    }
    assert_eq!(int(get(&evidence, "variable_load.restored_int")), 0x123456);
}

#[test]
fn load_command_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("load_command_vectors.flat.tsv");
    let game = evidence!("load_command_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("load_command_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "2");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.load"), get(&check, "handlers.40.game"));
}

#[test]
fn group_canvas_history_vectors_match_the_game_build() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::nested_u8;

    let sdk = evidence!("group_canvas_history_vectors.flat.tsv");
    let game = evidence!("group_canvas_history_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("group_canvas_history_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "10");
    assert_eq!(get(&diff, "differing_leaves"), "0");

    let initial = nested_u8(get(&sdk, "hide_child.frames.0.canvas_pixels"));
    assert_eq!(initial.len(), 4 * 4 * 4);
    assert!(initial.chunks_exact(4).all(|px| px == [0, 0, 255, 255]));
    let cleared = nested_u8(get(&sdk, "hide_child.frames.1.canvas_pixels"));
    assert_eq!(cleared.len(), 4 * 4 * 4);
    assert!(cleared.iter().all(|byte| *byte == 0));
    assert_eq!(get(&sdk, "hide_child.frames.1.dirty.count"), "1");
}
