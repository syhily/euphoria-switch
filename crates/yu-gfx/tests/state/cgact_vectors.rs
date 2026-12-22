use std::rc::Rc;

use yu_gfx::frame::Viewport;
use yu_gfx::layer::LayerKind;
use yu_gfx::layer::SizeU32;
use yu_gfx::state::GfxState;
use yu_gfx::state::config::GfxConfig;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

use crate::support::add;

#[test]
fn cgact_command_vectors_match_0474_handler() {
    use yu_model::event::ArgValue;
    use yu_model::event::Domain;
    use yu_model::event::VmEvent;
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;
    use yu_test_support::evidence::nested_u8;

    let evidence = evidence!("cgact_command_vectors.flat.tsv");
    let params = [
        "ID",
        "ID2",
        "SET",
        "X",
        "Y",
        "X2",
        "Y2",
        "SX",
        "SY",
        "SIZE",
        "MEIDO",
        "RECTPAINT3",
        "MERGE2",
        "COPY2",
    ];
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::script::yscm::Command {
                name: "CGACT".into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::script::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2")),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let slot = |n: &str| table.params("CGACT").unwrap().iter().position(|p| p.name == n).unwrap() as u8;
    let act = |state: &mut GfxState, args: &[(&str, Value)]| {
        let args: Vec<ArgValue> = args.iter().map(|(k, v)| ArgValue::new(slot(k), v.clone())).collect();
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
    let fill = nested_u8(get(&evidence, "rectpaint3_reversed_region.pixels"))[..4]
        .try_into()
        .unwrap();
    let fresh = || {
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        for id in [&a, &b] {
            let l = Rc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
            l.fill = Some(fill);
            l.kind = LayerKind::Image {
                size: Some(SizeU32 { width: 2, height: 2 }),
            };
        }
        (state, a, b)
    };
    let lookups = |path: &str| -> Vec<String> {
        get(&evidence, path)
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split(',')
            .map(|s| s.trim().trim_matches('"').to_string())
            .collect()
    };
    let raw = [-5i64, 99, -7, 88];

    let (mut state, _, _) = fresh();
    act(
        &mut state,
        &[
            ("ID", Value::Str(b"A".to_vec())),
            ("X", Value::Int(raw[0])),
            ("Y", Value::Int(raw[1])),
            ("X2", Value::Int(raw[2])),
            ("Y2", Value::Int(raw[3])),
        ],
    );
    assert_eq!(lookups("clamp_without_operation.lookups"), vec!["A"]);
    assert!(state.image_log.is_empty());
    assert!(
        state.diagnostics().iter().all(|d| d.severity != "Unimplemented"),
        "a no-op, not an unsupported command: {:?}",
        state.diagnostics()
    );

    let (mut state, a, b) = fresh();
    act(
        &mut state,
        &[
            ("ID", Value::Str(b"A".to_vec())),
            ("ID2", Value::Str(b"B".to_vec())),
            ("X", Value::Int(raw[0])),
            ("Y", Value::Int(raw[1])),
            ("X2", Value::Int(raw[2])),
            ("Y2", Value::Int(raw[3])),
            ("MERGE2", Value::Int(1)),
        ],
    );
    let snapshots: Vec<Vec<i64>> = get(&evidence, "raw_reversed_region_with_operation.coordinate_snapshots")
        .trim()
        .trim_start_matches('[')
        .trim_end_matches(']')
        .split("],[")
        .map(|group| group.split(',').map(|v| v.parse().expect("coordinate")).collect())
        .collect();
    assert_eq!(snapshots.last().unwrap(), &raw.to_vec(), "the coordinates stay raw");
    assert_eq!(int(get(&evidence, "raw_reversed_region_with_operation.flag7e")), 0);
    assert!(!state.nodes[&a].layer.alpha_aware, "the flag stays clear");
    let _ = b;

    let (mut state, a, _) = fresh();
    act(
        &mut state,
        &[
            ("ID", Value::Str(b"A".to_vec())),
            ("SET", Value::Int(0x00808080)),
            ("SIZE", Value::Int(1)),
            ("SX", Value::Int(4)),
            ("SY", Value::Int(4)),
            ("MEIDO", Value::Int(1)),
            ("RECTPAINT3", Value::Int(1)),
        ],
    );
    assert_eq!(lookups("size_is_terminal.lookups"), vec!["A"]);
    assert!(
        state.image_log.is_empty(),
        "no deferred operation: {:?}",
        state.image_log.iter().map(|op| op.action.name()).collect::<Vec<_>>()
    );
    assert_eq!(
        state.nodes[&a].layer.image_size(),
        Some(SizeU32 { width: 4, height: 4 }),
        "SIZE SX=4 SY=4"
    );
    assert!(!state.nodes[&a].layer.alpha_aware, "RECTPAINT3 never ran, so no flag");

    let (mut state, a, _) = fresh();
    act(
        &mut state,
        &[
            ("ID", Value::Str(b"A".to_vec())),
            ("SET", Value::Int(0x00808080)),
            ("MEIDO", Value::Int(1)),
            ("RECTPAINT3", Value::Int(1)),
        ],
    );
    let ops: Vec<&str> = state.image_log.iter().map(|op| op.action.name()).collect();
    assert_eq!(ops, vec!["meido"], "only the MEIDO dispatcher");
    assert_eq!(
        state.nodes[&a].layer.image_size(),
        Some(SizeU32 { width: 2, height: 2 })
    );
    assert!(!state.nodes[&a].layer.alpha_aware, "RECTPAINT3 never ran, so no flag");

    let (mut state, a, _) = fresh();
    act(
        &mut state,
        &[
            ("ID", Value::Str(b"A".to_vec())),
            ("SET", Value::Int(0x00010203)),
            ("X", Value::Int(1)),
            ("Y", Value::Int(1)),
            ("X2", Value::Int(0)),
            ("Y2", Value::Int(0)),
            ("RECTPAINT3", Value::Int(1)),
        ],
    );
    assert_eq!(int(get(&evidence, "rectpaint3_reversed_region.flag7e")), 1);
    assert!(state.nodes[&a].layer.alpha_aware, "the flag follows the command");
    assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());

    for case in ["size_flag_copy_set", "size_flag_copy_clear"] {
        let source_flag = int(get(&evidence, &format!("{case}.source_flag7e"))) != 0;
        let target_flag = int(get(&evidence, &format!("{case}.target_flag7e"))) != 0;
        assert_eq!(target_flag, source_flag, "{case}");
        assert_eq!(ints(get(&evidence, &format!("{case}.size"))), vec![4, 4], "{case}");
        let (mut state, a, b) = fresh();
        Rc::make_mut(&mut state.nodes.get_mut(&a).expect("source").layer).alpha_aware = source_flag;
        Rc::make_mut(&mut state.nodes.get_mut(&b).expect("target").layer).alpha_aware = !source_flag;
        act(
            &mut state,
            &[
                ("ID", Value::Str(b"A".to_vec())),
                ("ID2", Value::Str(b"B".to_vec())),
                ("SX", Value::Int(4)),
                ("SY", Value::Int(4)),
                ("SIZE", Value::Int(1)),
            ],
        );
        assert_eq!(
            state.nodes[&b].layer.alpha_aware, target_flag,
            "{case}: SIZE copies the source transparency flag to the target"
        );
        assert_eq!(
            state.nodes[&b].layer.image_size(),
            Some(SizeU32 { width: 4, height: 4 }),
            "{case}"
        );
    }
}

#[test]
fn cgact_command_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("cgact_command_vectors.flat.tsv");
    let game = evidence!("cgact_command_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("cgact_command_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "8");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for (twin, name) in [("cgact", "cgact"), ("lookup", "lookup")] {
        let game = get(&check, &format!("code.{name}.generated"));
        let harness = get(&check, &format!("code.{name}.harness"));
        assert_eq!(get(&diff, &format!("twins.{twin}")), game, "{twin}");
        assert_eq!(game, harness, "{name}: the game harness constant is the mapped twin");
    }
}
