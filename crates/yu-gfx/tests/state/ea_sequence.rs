use yu_gfx::frame::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

use crate::support::add;
use crate::support::apply_cg_named_test;

#[test]
fn ea_sequence_matches_0474_vectors() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::nested_u8;

    for evidence in [
        evidence!("ea_sequence_vectors.flat.tsv"),
        evidence!("ea_sequence_vectors_game.flat.tsv"),
    ] {
        let command = |name: &str, params: &[&str]| yu_format::script::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::script::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(matches!(*n, "ID" | "ID2" | "FILE")),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::script::yscm::CommandTable {
                version: 474,
                commands: vec![
                    command("CG", &["ID", "E", "A", "FILE", "Z", "X", "Y"]),
                    command("CGACT", &["ID", "ID2", "SET", "RECTPAINT3", "COPY"]),
                    command("CGINFO", &["ID", "E", "A"]),
                ],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let slot = |cmd: &str, n: &str| table.params(cmd).unwrap().iter().position(|p| p.name == n).unwrap() as u8;
        let cgact = |state: &mut GfxState, args: &[(&str, Value)]| {
            let args: Vec<ArgValue> = args
                .iter()
                .map(|(k, v)| ArgValue::new(slot("CGACT", k), v.clone()))
                .collect();
            state.on_event(
                &(VmEvent::DomainCall {
                    frame: 1,
                    domain: Domain::Graphics,
                    name: "CGACT".into(),
                    args,
                    script: None,
                    pc: None,
                }),
            );
        };
        let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue, bool)]| {
            apply_cg_named_test(
                state,
                id,
                None,
                &params
                    .iter()
                    .map(|(k, v, o)| (std::rc::Rc::from(*k), v.clone(), *o))
                    .collect::<Vec<_>>(),
            );
        };
        let info = |state: &mut GfxState, id: &[u8], field: &str| -> i64 {
            match state
                .query_info_with(
                    "CGINFO",
                    &[
                        ArgValue::new(slot("CGINFO", "ID"), Value::Str(id.to_vec())),
                        ArgValue::new(slot("CGINFO", field), Value::Int(1)),
                    ],
                    None,
                )
                .unwrap()
            {
                Value::Int(v) => v,
                other => panic!("{other:?}"),
            }
        };
        let intv = |v: i64| EngineValue::Int(v);

        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        cg(&mut state, b"A", &[("E", intv(0), false), ("A", intv(128), false)]);
        cgact(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("SET", Value::Int(0x8080)),
                ("RECTPAINT3", Value::Int(1)),
            ],
        );
        let base = "cg_cginfo_cgact_flush";
        assert_eq!(
            info(&mut state, b"A", "E"),
            int(get(&evidence, &format!("{base}.before_flush.live_e")))
        );
        assert_eq!(
            info(&mut state, b"A", "A"),
            int(get(&evidence, &format!("{base}.before_flush.live_a")))
        );
        {
            let layer = &state.tree.nodes[&a].layer;
            assert_eq!(
                i64::from(layer.pending_visible),
                int(get(&evidence, &format!("{base}.pending.pending_e")))
            );
            assert_eq!(
                i64::from(layer.pending_visible_dirty),
                int(get(&evidence, &format!("{base}.pending.pending_e_flag")))
            );
            assert_eq!(
                i64::from(layer.pending_alpha),
                int(get(&evidence, &format!("{base}.pending.pending_a")))
            );
            assert_eq!(
                i64::from(layer.pending_alpha_dirty),
                int(get(&evidence, &format!("{base}.pending.pending_a_flag")))
            );
        }
        state.on_event(&VmEvent::FrameEnd { frame: 1 });
        assert_eq!(
            info(&mut state, b"A", "E"),
            int(get(&evidence, &format!("{base}.after_flush.live_e")))
        );
        assert_eq!(
            info(&mut state, b"A", "A"),
            int(get(&evidence, &format!("{base}.after_flush.live_a")))
        );
        assert_eq!(get(&evidence, &format!("{base}.flush_order")).trim(), "[\"A\"]");

        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 200, 0);
        for _ in 0..2 {
            cg(&mut state, b"A", &[("A", intv(30), true)]);
        }
        let base = "relative_alpha_uses_live";
        let layer = &state.tree.nodes[&a].layer;
        assert_eq!(
            i64::from(layer.pending_alpha),
            int(get(&evidence, &format!("{base}.after_two_writes.pending_a")))
        );
        assert_eq!(
            i64::from(layer.pending_alpha_dirty),
            int(get(&evidence, &format!("{base}.after_two_writes.pending_a_flag")))
        );
        assert_eq!(
            i64::from(layer.alpha),
            int(get(&evidence, &format!("{base}.after_two_writes.live_a")))
        );
        assert_eq!(
            info(&mut state, b"A", "A"),
            int(get(&evidence, &format!("{base}.cginfo_before_flush")))
        );
        state.on_event(&VmEvent::FrameEnd { frame: 1 });
        assert_eq!(
            info(&mut state, b"A", "A"),
            int(get(&evidence, &format!("{base}.after_flush.live_a")))
        );
        assert_eq!(int(get(&evidence, &format!("{base}.after_flush.live_a"))), 230);

        for i in 0.. {
            let base = format!("cg_alpha_operator_matrix.operators.{i}");
            if !evidence.iter().any(|(path, _)| path == &format!("{base}.operator")) {
                break;
            }
            let op = int(get(&evidence, &format!("{base}.operator"))) as u8;
            let expected = int(get(&evidence, &format!("{base}.pending_a")));
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 200, 0);
            let mut arg = ArgValue::new(slot("CG", "A"), Value::Int(if op == 2 { -30 } else { 30 }));
            arg.offset = matches!(op, 1 | 2);
            arg.compound = op;
            state.apply_cg_parts(b"A", None, &[arg], 1, None, None);
            assert_eq!(i64::from(state.tree.nodes[&a].layer.pending_alpha), expected);
            assert_eq!(state.tree.nodes[&a].layer.alpha, 200, "operator {op}");
        }
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 200, 0);
        let mut arg = ArgValue::new(slot("CG", "A"), Value::Int(0));
        arg.compound = 4;
        state.apply_cg_parts(b"A", None, &[arg], 1, None, None);
        assert_eq!(i64::from(state.tree.nodes[&a].layer.pending_alpha), 200);

        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        add(&mut state, "A", 200, 0);
        let b = add(&mut state, "B", 256, 1);
        cg(&mut state, b"B", &[("E", intv(0), false)]);
        cgact(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("ID2", Value::Str(b"B".to_vec())),
                ("COPY", Value::Int(1)),
            ],
        );
        let base = "copy_keeps_target_pending_e";
        let layer = &state.tree.nodes[&b].layer;
        assert_eq!(
            i64::from(layer.pending_visible),
            int(get(&evidence, &format!("{base}.B.pending_e")))
        );
        assert_eq!(
            i64::from(layer.pending_visible_dirty),
            int(get(&evidence, &format!("{base}.B.pending_e_flag")))
        );
        assert_eq!(
            info(&mut state, b"B", "E"),
            nested_u8(get(&evidence, &format!("{base}.info_B")))[0] as i64
        );
        assert_eq!(
            info(&mut state, b"B", "A"),
            nested_u8(get(&evidence, &format!("{base}.info_B")))[1] as i64
        );
        assert_eq!(
            nested_u8(get(&evidence, &format!("{base}.B_pixels"))),
            nested_u8(get(&evidence, &format!("{base}.A_pixels"))),
            "the pixels come from the source"
        );
        assert_eq!(
            nested_u8(get(&evidence, &format!("{base}.A_pixels"))),
            [[1u8, 2, 3, 4]; 4].concat()
        );

        for i in 0.. {
            let base = format!("cg_missing_layer_no_creation.cases.{i}");
            if !evidence.iter().any(|(p, _)| p == &format!("{base}.return")) {
                break;
            }
            assert_eq!(int(get(&evidence, &format!("{base}.return"))), 0);
            assert_eq!(int(get(&evidence, &format!("{base}.loads"))), 0, "no loader call");
            let args = nested_u8(get(&evidence, &format!("{base}.args")));
            let mut params: Vec<(&str, EngineValue, bool)> = Vec::new();
            for &kw in &args[1..] {
                params.push((if kw == 2 { "A" } else { "Z" }, intv(0), false));
            }
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let before = state.tree.nodes.len();
            cg(&mut state, b"X", &params);
            assert_eq!(state.tree.nodes.len(), before, "{base}: A and Z do not create a node");
            assert!(state.assets.preload_pending.is_empty(), "{base}: nothing is loaded");
        }
        assert_eq!(int(get(&evidence, "cgend_id_release_path.return")), 0);
        assert_eq!(int(get(&evidence, "cgend_id_release_path.refcount_after")), 0);
    }
    let diff = evidence!("ea_sequence_vectors_game_diff.flat.tsv");
    for case in [
        "cg_cginfo_cgact_flush",
        "relative_alpha_uses_live",
        "group_cgact_flushes_before_operation",
        "copy_keeps_target_pending_e",
        "file_rebind_keeps_pending",
        "resize_keeps_pending",
        "cg_alpha_operator_matrix",
        "cgend_id_release_path",
        "cg_missing_layer_no_creation",
    ] {
        assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
    }
    assert_eq!(get(&diff, "identical_cases"), "9");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for (twins, derived) in [
        ("twins.cginfo", "derived.cginfo_handler.game"),
        ("twins.cgend", "derived.cgend_handler.game"),
        ("twins.info_read", "derived.cginfo_value_read.game"),
    ] {
        assert_eq!(get(&diff, twins), get(&check, derived), "{twins}");
    }
}
