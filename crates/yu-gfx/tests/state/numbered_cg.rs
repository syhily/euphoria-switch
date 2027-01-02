use std::rc::Rc;

use yu_gfx::frame::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerId;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;

use crate::support::add;
use crate::support::apply_cg_named_test;
use crate::support::screen_layer_ids;
use crate::support::state;

#[test]
fn lint_and_lint2_queries_match_numbered_and_scalar_writes() {
    fn configured() -> (GfxState, ParamTable) {
        let params = ["ID", "LINT", "LINT2"];
        let cmd = yu_format::script::yscm::Command {
            name: "CGINFO".into(),
            argc: params.len() as u8,
            args: params
                .into_iter()
                .map(|n| yu_format::script::yscm::Arg {
                    name: n.into(),
                    flag: u8::from(n == "ID"),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::script::yscm::CommandTable {
                version: 474,
                commands: vec![cmd],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(
            table.clone(),
            GfxConfig::new(Viewport::new(100, 100)).with_button_number_info(true),
        );
        state.script.cg_names = vec![Some(std::rc::Rc::from("LINT")), Some(std::rc::Rc::from("LINT2"))];
        apply_cg_named_test(
            &mut state,
            b"BTN_A1",
            None,
            &[
                (std::rc::Rc::from("FILE"), EngineValue::Str(b"img".to_vec()), false),
                (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
            ],
        );
        (state, table)
    }

    fn query(state: &mut GfxState, table: &ParamTable, id: &[u8], field: &str) -> Value {
        let slot = |name: &str| {
            table
                .params("CGINFO")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8
        };
        state
            .query_info_with(
                "CGINFO",
                &[
                    ArgValue::new(slot("ID"), Value::Str(id.to_vec())),
                    ArgValue::new(slot(field), Value::Int(1)),
                ],
                None,
            )
            .unwrap()
    }

    let (mut scalar, table) = configured();
    scalar.apply_cg_parts(
        b"BTN_A1",
        None,
        &[ArgValue::new(0, Value::Int(11)), ArgValue::new(1, Value::Int(22))],
        5,
        Some(1),
        Some(2),
    );
    assert_eq!(query(&mut scalar, &table, b"BTN_A1", "LINT"), Value::Int(11));
    assert_eq!(query(&mut scalar, &table, b"BTN_A1", "LINT2"), Value::Int(22));
    assert_eq!(query(&mut scalar, &table, b"MISSING", "LINT"), Value::Int(0));
    assert_eq!(query(&mut scalar, &table, b"MISSING", "LINT2"), Value::Int(0));

    let (mut batch, table) = configured();
    let names = [b"A".to_vec()];
    for slot in [0, 1] {
        batch.apply_numbered_cg(yu_model::event::NumberedCg {
            prefix: b"BTN_",
            names: &names,
            suffix: b"1",
            slot,
            frame: 5,
            script: 1,
            pc: 2,
        });
    }
    assert_eq!(query(&mut batch, &table, b"BTN_A1", "LINT"), Value::Int(1));
    assert_eq!(query(&mut batch, &table, b"BTN_A1", "LINT2"), Value::Int(1));
    assert_eq!(query(&mut batch, &table, b"MISSING", "LINT"), Value::Int(0));
    assert_eq!(query(&mut batch, &table, b"MISSING", "LINT2"), Value::Int(0));
}

#[test]
fn numbered_cg_matches_individual_writes_including_aliases_and_missing_layers() {
    let mut batch = state();
    let mut scalar = state();
    for s in [&mut batch, &mut scalar] {
        s.script.cg_names = vec![Some(std::rc::Rc::from("LINT2"))];
        add(s, "BTN_A1", 256, 0);
        add(s, "BTN_B1", 256, 1);
    }
    let a = LayerId::new(b":/W0/BTN_A1");
    let held = Rc::clone(&batch.tree.nodes[&a].layer);
    let names = [
        b"A".to_vec(),
        b"B".to_vec(),
        b"new".to_vec(),
        b"A".to_vec(),
        b"x/../BTN_B".to_vec(),
    ];
    let mut host = yu_gfx::host::GfxHost::new(std::rc::Rc::new(std::cell::RefCell::new(batch)));
    for (i, name) in names.iter().enumerate() {
        let id = [b"BTN_".as_slice(), name, b"1"].concat();
        scalar.apply_cg_parts(
            &id,
            None,
            &[ArgValue::new(0, Value::Int(i as i64 + 1))],
            5,
            Some(1),
            Some(2),
        );
    }
    yu_model::event::GraphicsHost::apply_numbered_cg(
        &mut host,
        yu_model::event::NumberedCg {
            prefix: b"BTN_",
            names: &names,
            suffix: b"1",
            slot: 0,
            frame: 5,
            script: 1,
            pc: 2,
        },
    );
    let shared = host.state();
    let actual = shared.borrow();
    assert_eq!(actual.tree.nodes.len(), scalar.tree.nodes.len());
    for (id, expected) in &scalar.tree.nodes {
        assert_eq!(actual.tree.nodes[id].layer, expected.layer);
    }
    assert_eq!(
        actual.tree.nodes[&a].layer.extra.get("LINT2"),
        Some(&EngineValue::Int(4))
    );
    assert!(!held.extra.contains_key("LINT2"));
}

#[test]
fn button_number_rewrites_preserve_held_layers_and_skip_identical_values() {
    let mut state = state();
    state.script.cg_names = vec![Some(std::rc::Rc::from("LINT2")), Some(std::rc::Rc::from("LINT"))];
    let id = add(&mut state, "BUTTON", 256, 0);
    for (slot, name) in [(0, "LINT2"), (1, "LINT")] {
        let set = |value| ArgValue::new(slot, Value::Int(value));
        state.apply_cg_parts(b"BUTTON", None, &[set(17)], 1, None, None);
        let snapshot = Rc::clone(&state.tree.nodes[&id].layer);
        state.apply_cg_parts(b"BUTTON", None, &[set(17)], 2, None, None);
        assert!(Rc::ptr_eq(&snapshot, &state.tree.nodes[&id].layer));
        state.apply_cg_parts(b"BUTTON", None, &[set(18)], 3, None, None);
        assert_eq!(snapshot.extra.get(name), Some(&EngineValue::Int(17)));
        assert_eq!(state.tree.nodes[&id].layer.extra.get(name), Some(&EngineValue::Int(18)));
    }
}

#[test]
fn cg_fast_path_skips_layer_clone_on_noop_and_applies_mutations() {
    let mut state = state();
    state.script.cg_names = vec![
        Some(std::rc::Rc::from("ID")),
        Some(std::rc::Rc::from("A")),
        Some(std::rc::Rc::from("Z")),
        Some(std::rc::Rc::from("X")),
    ];
    let a = add(&mut state, "A", 0, 0);
    let b = add(&mut state, "B", 256, 1);
    state.apply_cg_parts(b"A", None, &[ArgValue::new(1, Value::Int(0))], 1, None, None);
    let held = Rc::clone(&state.tree.nodes.get(&a).expect("A").layer);
    state.apply_cg_parts(b"A", None, &[ArgValue::new(1, Value::Int(0))], 1, None, None);
    assert!(Rc::ptr_eq(&held, &state.tree.nodes.get(&a).expect("A").layer));

    state.apply_cg_parts(
        b"A",
        None,
        &[
            ArgValue::new(1, Value::Int(256)),
            ArgValue::new(2, Value::Int(10)),
            ArgValue::new(3, Value::Int(12)),
        ],
        2,
        None,
        None,
    );
    let updated = &state.tree.nodes.get(&a).expect("A").layer;
    assert_eq!(updated.alpha, 0);
    assert_eq!(updated.pending_alpha, 256);
    assert_eq!(updated.z, 10);
    assert_eq!(updated.transform.x, 12.0);
    assert_eq!(screen_layer_ids(&state.frame()), vec![b.display()]);
    state.on_event(&VmEvent::FrameEnd { frame: 2 });
    assert_eq!(state.tree.nodes.get(&a).expect("A").layer.alpha, 256);
    assert_eq!(screen_layer_ids(&state.frame()), vec![b.display(), a.display()]);
}
