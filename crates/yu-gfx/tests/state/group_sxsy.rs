use std::rc::Rc;

use yu_gfx::frame::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerKind;
use yu_gfx::layer::SizeU32;
use yu_gfx::path;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
use yu_test_support::evidence;

use crate::support::apply_cg_named_test;

#[test]
fn group_sxsy_commits_pending_ea_before_compose() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("render_frame_timing_vectors.flat.tsv");
    let command = |name: &str, params: &[&str]| yu_format::script::yscm::Command {
        name: name.into(),
        argc: params.len() as u8,
        args: params
            .iter()
            .map(|n| yu_format::script::yscm::Arg {
                name: (*n).into(),
                flag: u8::from(*n == "ID"),
                kind: 0,
            })
            .collect(),
    };
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![command("CG", &["ID", "E", "A", "X", "Y", "Z", "SX", "SY"])],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let mut state = GfxState::new(table, GfxConfig::new(Viewport::new(16, 16)));
    let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, i64)]| {
        apply_cg_named_test(
            state,
            id,
            None,
            &params
                .iter()
                .map(|(k, v)| (std::rc::Rc::from(*k), EngineValue::Int(*v), false))
                .collect::<Vec<_>>(),
        );
    };
    cg(&mut state, b"G/", &[("SX", 2), ("SY", 2), ("Z", 20)]);
    apply_cg_named_test(
        &mut state,
        b"G/C",
        None,
        &[
            (std::rc::Rc::from("FILE"), EngineValue::Str(b"img".to_vec()), false),
            (std::rc::Rc::from("SX"), EngineValue::Int(2), false),
            (std::rc::Rc::from("SY"), EngineValue::Int(2), false),
            (std::rc::Rc::from("Z"), EngineValue::Int(5), false),
        ],
    );
    let child = path::normalize(b"G/C", None, false).path;
    {
        let l = Rc::make_mut(&mut state.tree.nodes.get_mut(&child).expect("child").layer);
        l.fill = Some([100, 100, 100, 255]);
        l.kind = LayerKind::Image {
            size: Some(SizeU32 { width: 2, height: 2 }),
        };
        l.alpha_aware = false;
        l.set_pending_alpha(128, false);
    }
    cg(&mut state, b"G/", &[("SX", 3)]);
    assert_eq!(
        i64::from(state.tree.nodes[&child].layer.alpha),
        int(get(
            &evidence,
            "group_sxsy_early_commit_and_compose.child_live_alpha_after_cg"
        )),
        "the child's pending alpha is live right after the command"
    );
    assert!(!state.tree.nodes[&child].layer.pending_alpha_dirty);
    let events = get(
        &evidence,
        "group_sxsy_early_commit_and_compose.events_during_cg_group_sx",
    );
    let flush = events.find("ea_flush_0x426c74").expect("flush event");
    let compose = events.find("compose_0x421911").expect("compose event");
    assert!(flush < compose, "the flush precedes the compose");
    let size = nested_u8(get(&evidence, "group_sxsy_early_commit_and_compose.group_size"));
    assert_eq!(size, [3, 2]);
    assert_eq!(
        nested_u8(get(&evidence, "group_sxsy_early_commit_and_compose.group_pixel0")),
        [50, 50, 50, 128],
        "the child at alpha 128 over the cleared group canvas"
    );
    assert_eq!(int(get(&evidence, "normal_frame.a_live_alpha")), 128);
    assert_eq!(int(get(&evidence, "frame_skip_0x5b3600.a_live_alpha")), 64);
    assert_eq!(int(get(&evidence, "frame_skip_0x5b3600.next_skip_flag")), 0);
}

#[test]
fn frame_timing_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("render_frame_timing_vectors.flat.tsv");
    let game = evidence!("render_frame_timing_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("render_frame_timing_vectors_game_diff.flat.tsv");
    for case in [
        "normal_frame",
        "rerun_flag_0x7e06c0",
        "frame_skip_0x5b3600",
        "group_sxsy_early_commit_and_compose",
    ] {
        assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
    }
    assert_eq!(get(&diff, "identical_cases"), "4");
}

#[test]
fn residual_vectors_on_the_game_build_differ_only_in_thumbnail_compression() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("render_residual_vectors.flat.tsv");
    let game = evidence!("render_residual_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    let mut differing = Vec::new();
    for (path, value) in &sdk {
        let got = get(&game, path);
        if got != value {
            assert!(
                path.starts_with("r6_save_thumbnail.euphoria_112x84.")
                    && (path.ends_with("compressed_len") || path.ends_with("total_slot_bytes")),
                "{path}: {value} -> {got}"
            );
            differing.push(path.clone());
        }
    }
    let diff = evidence!("render_residual_vectors_game_diff.flat.tsv");
    let mut listed = Vec::new();
    for (path, value) in &diff {
        if path.starts_with("leaves.") && path.ends_with(".path") {
            listed.push(value.trim_matches('"').to_string());
        }
    }
    listed.sort();
    differing.sort();
    assert_eq!(listed, differing);
    assert_eq!(differing.len(), 2);
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(
        get(&diff, "twins.save_serializer"),
        get(&check, "paired.save_serializer.game")
    );
    assert_eq!(get(&diff, "twins.cginfo"), get(&check, "derived.cginfo_handler.game"));
}
