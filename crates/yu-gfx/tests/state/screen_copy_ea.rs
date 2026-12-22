use std::rc::Rc;

use yu_gfx::frame::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerId;
use yu_gfx::op::CopySource;
use yu_gfx::state::GfxState;
use yu_gfx::state::config::GfxConfig;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

use crate::support::add;
use crate::support::apply_cg_named_test;

#[test]
fn screen_copy_reads_the_command_time_composition_after_the_flush() {
    use yu_model::event::ArgValue;
    use yu_model::event::Domain;
    use yu_model::event::VmEvent;
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

    let sdk = evidence!("screen_copy_timing_vectors.flat.tsv");
    let game = evidence!("screen_copy_timing_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("screen_copy_timing_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "3");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    let normalized = evidence!("sdk_game_map_normalized.flat.tsv");
    for (twin, key) in [
        ("classify", "code.pathnorm.generated"),
        ("lookup", "code.lookup.generated"),
        ("flush", "code.flush.generated"),
        ("compose", "paired.compose.game"),
        ("dirty", "code.dirty.generated"),
        ("cgact", "code.cgact.generated"),
    ] {
        assert_eq!(get(&diff, &format!("twins.{twin}")), get(&check, key), "{twin}");
    }
    assert_eq!(get(&diff, "twins.copy2"), get(&normalized, "0x42bc48.game"));
    for case in ["hide_fg", "repaint_fg"] {
        let base = format!("{case}.");
        assert_eq!(
            get(&sdk, &format!("{base}key_steps")),
            r#"["classify","lookup","flush","compose(in_dl=1)","classify","lookup","copy2"]"#,
            "{case}"
        );
        assert_eq!(get(&sdk, &format!("{base}frame_end_steps")), r#"["compose(in_dl=0)"]"#);
        assert_eq!(int(get(&sdk, &format!("{base}root_flag7e_frame_end"))), 1);
        assert_eq!(int(get(&sdk, &format!("{base}root_flag7e_cgact"))), 0);
        assert_eq!(
            get(&sdk, &format!("{base}copy")),
            get(&sdk, &format!("{base}root_after_cgact")),
            "{case}: the copy is the composition made inside the CGACT"
        );
        assert_ne!(
            get(&sdk, &format!("{base}copy")),
            get(&sdk, &format!("{base}c1")),
            "{case}: the copy is not the frame-end buffer"
        );
        assert_eq!(get(&sdk, &format!("{base}copy")), get(&sdk, &format!("{base}copy2")));
        assert_eq!(get(&sdk, &format!("{base}jobs_during_cgact.0.parent")), "\":/W0\"");
    }
    assert_eq!(ints(get(&sdk, "hide_fg.c1")), [128, 0, 128, 255]);
    assert_eq!(ints(get(&sdk, "hide_fg.copy")), [0, 0, 255, 255]);
    assert_eq!(int(get(&sdk, "hide_fg.fg_live_e")), 0);
    assert_eq!(ints(get(&sdk, "repaint_fg.copy")), [0, 128, 128, 255]);

    let command = |name: &str, params: &[&str]| yu_format::script::yscm::Command {
        name: name.into(),
        argc: params.len() as u8,
        args: params
            .iter()
            .map(|n| yu_format::script::yscm::Arg {
                name: (*n).into(),
                flag: u8::from(matches!(*n, "ID" | "ID2")),
                kind: 0,
            })
            .collect(),
    };
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![
                command("CG", &["ID", "E", "A", "Z"]),
                command("CGACT", &["ID", "ID2", "SET", "COPY2", "RECTPAINT"]),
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
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let d = add(&mut state, "D", 256, -1);
    Rc::make_mut(&mut state.nodes.get_mut(&d).unwrap().layer).visible = false;
    let bg = add(&mut state, "BG", 256, 0);
    let fg = add(&mut state, "FG", 128, 1);
    apply_cg_named_test(
        &mut state,
        b"FG",
        None,
        &[(std::rc::Rc::from("E"), EngineValue::Int(0), false)],
    );
    assert_eq!(i64::from(state.nodes[&fg].layer.pending_visible), 0);
    cgact(
        &mut state,
        &[
            ("ID", Value::Str(b":/W0/".to_vec())),
            ("ID2", Value::Str(b"D".to_vec())),
            ("COPY2", Value::Int(1)),
        ],
    );
    let layer = &state.nodes[&fg].layer;
    assert_eq!(
        i64::from(layer.visible),
        0,
        "the layer-set CGACT flushed pending E first"
    );
    assert_eq!(i64::from(layer.pending_visible_dirty), 0);
    let op = state.copy_log.last().expect("the copy op");
    assert!(matches!(op.source, CopySource::Screen(_)), "{:?}", op.source);
    assert_eq!(op.dest, d);
    let snapshot = state
        .screen_snapshots
        .get(&op.id)
        .expect("the screen snapshot taken at the command");
    let drawn: Vec<LayerId> = snapshot.replay_layers().iter().map(|l| l.id.clone()).collect();
    assert!(drawn.contains(&bg), "{drawn:?}");
    assert!(
        !drawn.contains(&fg),
        "the snapshot is composed after the flush: {drawn:?}"
    );
}
