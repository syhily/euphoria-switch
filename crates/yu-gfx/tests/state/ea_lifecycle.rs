use yu_gfx::frame::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::path;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

use crate::support::add;
use crate::support::apply_cg_named_test;

#[test]
fn ea_lifecycle_matches_0474_vectors() {
    use yu_model::event::ArgValue;
    use yu_model::event::Domain;
    use yu_model::event::VmEvent;
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::nested_u8;

    for evidence in [
        evidence!("ea_lifecycle_vectors.flat.tsv"),
        evidence!("ea_lifecycle_vectors_game.flat.tsv"),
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
                    command("CG", &["ID", "E", "A", "FILE", "X", "Y", "Z", "SX", "SY"]),
                    command("CGACT", &["ID", "ID2", "SET", "RECTPAINT3"]),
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
        let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue)]| {
            apply_cg_named_test(
                state,
                id,
                None,
                &params
                    .iter()
                    .map(|(k, v)| (std::rc::Rc::from(*k), v.clone(), false))
                    .collect::<Vec<_>>(),
            );
        };
        let intv = |v: i64| EngineValue::Int(v);

        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        for _ in 0..2 {
            cg(&mut state, b"A", &[("E", intv(0))]);
        }
        let layer = &state.tree.nodes[&a].layer;
        assert_eq!(
            i64::from(layer.visible),
            int(get(&evidence, "same_tick_repeated_e.live_e"))
        );
        assert_eq!(
            i64::from(layer.pending_visible),
            int(get(&evidence, "same_tick_repeated_e.pending_e"))
        );
        assert_eq!(
            i64::from(layer.pending_visible_dirty),
            int(get(&evidence, "same_tick_repeated_e.flag"))
        );

        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        cg(&mut state, b"A", &[("E", intv(0)), ("A", intv(128))]);
        cgact(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("SET", Value::Int(1)),
                ("RECTPAINT3", Value::Int(1)),
            ],
        );
        let base = "normal_cgact_no_flush";
        let layer = &state.tree.nodes[&a].layer;
        assert_eq!(
            i64::from(layer.pending_visible),
            int(get(&evidence, &format!("{base}.pending_e")))
        );
        assert_eq!(
            i64::from(layer.pending_visible_dirty),
            int(get(&evidence, &format!("{base}.pending_e_flag")))
        );
        assert_eq!(
            i64::from(layer.pending_alpha),
            int(get(&evidence, &format!("{base}.pending_a")))
        );
        assert_eq!(
            i64::from(layer.pending_alpha_dirty),
            int(get(&evidence, &format!("{base}.pending_a_flag")))
        );
        assert_eq!(i64::from(layer.visible), int(get(&evidence, &format!("{base}.live_e"))));
        assert_eq!(i64::from(layer.alpha), int(get(&evidence, &format!("{base}.live_a"))));

        let tree = |state: &mut GfxState| {
            cg(
                state,
                b"A/",
                &[
                    ("X", intv(0)),
                    ("Y", intv(0)),
                    ("Z", intv(0)),
                    ("SX", intv(2)),
                    ("SY", intv(2)),
                ],
            );
            for name in ["B", "C"] {
                let path = format!("A/{name}");
                cg(
                    state,
                    path.as_bytes(),
                    &[
                        ("FILE", EngineValue::Str(b"img".to_vec())),
                        ("Z", intv(1)),
                        ("X", intv(0)),
                        ("Y", intv(0)),
                    ],
                );
            }
        };
        let pending = |state: &mut GfxState, name: &str, e: Option<i64>, a: i64| {
            let path = if name == "A" {
                "A/".to_string()
            } else {
                format!("A/{name}")
            };
            let mut params = Vec::new();
            if let Some(e) = e {
                params.push(("E", intv(e)));
            }
            params.push(("A", intv(a)));
            cg(state, path.as_bytes(), &params);
        };
        for (key, early) in [("frame_flush_preorder", false), ("group_cgact_early_flush", true)] {
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            tree(&mut state);
            if early {
                cg(&mut state, b"A/C", &[("E", intv(0))]);
                state.flush_pending_ea();
            }
            pending(&mut state, "A", Some(0), 128);
            pending(&mut state, "B", Some(0), 64);
            pending(&mut state, "C", None, 32);
            if early {
                cgact(
                    &mut state,
                    &[("ID", Value::Str(b"A/".to_vec())), ("RECTPAINT3", Value::Int(1))],
                );
            } else {
                state.on_event(&VmEvent::FrameEnd { frame: 1 });
            }
            let order: Vec<String> = get(&evidence, &format!("{key}.order"))
                .trim()
                .trim_start_matches('[')
                .trim_end_matches(']')
                .split(',')
                .map(|s| s.trim().trim_matches('"').to_string())
                .collect();
            let expected_order: Vec<String> = if early {
                vec!["A", "B", "C", "A"]
            } else {
                vec!["A", "B", "C"]
            }
            .into_iter()
            .map(String::from)
            .collect();
            assert_eq!(order, expected_order, "{key}: preorder");
            for (i, name) in ["A", "B", "C"].iter().enumerate() {
                let layer_path = if *name == "A" {
                    path::normalize(b"A/", None, true).path
                } else {
                    path::normalize(format!("A/{name}").as_bytes(), None, false).path
                };
                let layer = &state.tree.nodes[&layer_path].layer;
                let base = format!("{key}.live.{i}");
                assert_eq!(
                    i64::from(layer.visible),
                    int(get(&evidence, &format!("{base}.live_e"))),
                    "{key} {name} live E"
                );
                assert_eq!(
                    i64::from(layer.alpha),
                    int(get(&evidence, &format!("{base}.live_a"))),
                    "{key} {name} live A"
                );
                assert_eq!(
                    i64::from(layer.pending_visible_dirty),
                    int(get(&evidence, &format!("{base}.pending_e_flag"))),
                    "{key} {name} E flag"
                );
                assert_eq!(
                    i64::from(layer.pending_alpha_dirty),
                    int(get(&evidence, &format!("{base}.pending_a_flag"))),
                    "{key} {name} A flag"
                );
            }
        }
        assert_eq!(get(&evidence, "frame_flush_preorder.pending_flags_cleared"), "true");

        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        cg(&mut state, b"A", &[("E", intv(0)), ("A", intv(128))]);
        cg(&mut state, b"A", &[("FILE", EngineValue::Str(b"x".to_vec()))]);
        let layer = &state.tree.nodes[&a].layer;
        assert_eq!(
            i64::from(layer.pending_visible),
            int(get(&evidence, "file_rebind_keeps_pending.pending_e"))
        );
        assert_eq!(
            i64::from(layer.pending_alpha),
            int(get(&evidence, "file_rebind_keeps_pending.pending_a"))
        );
        assert!(layer.pending_visible_dirty && layer.pending_alpha_dirty);
        assert_eq!(
            nested_u8(get(&evidence, "file_rebind_keeps_pending.new_pixels")),
            vec![0x21; 16],
            "the loader stub returns 0x21 pixels"
        );
        assert_eq!(get(&evidence, "cgend_release_path.buffer_kept"), "true");
        assert_eq!(int(get(&evidence, "cgend_release_path.refcount")), 1);
    }
    let diff = evidence!("ea_lifecycle_vectors_game_diff.flat.tsv");
    for case in [
        "same_tick_repeated_e",
        "normal_cgact_no_flush",
        "frame_flush_preorder",
        "group_cgact_early_flush",
        "file_rebind_keeps_pending",
        "cgend_release_path",
    ] {
        assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
    }
    assert_eq!(get(&diff, "identical_cases"), "6");
}
