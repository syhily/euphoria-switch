use std::rc::Rc;

use yu_gfx::frame::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::Layer;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::path;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::state::frame::TextureSampler;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

use crate::support::apply_cg_named_test;

#[test]
fn cginfo_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;

    let sdk = evidence!("p0_cginfo_vectors.flat.tsv");
    let game = evidence!("p0_cginfo_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p0_cginfo_vectors_game_diff.flat.tsv");
    for case in ["basic_queries", "onmouse", "trim"] {
        assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
    }
    assert_eq!(get(&diff, "identical_cases"), "3");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    for (twins, derived) in [
        ("twins.cginfo", "derived.cginfo_handler.game"),
        ("twins.info_read", "derived.cginfo_value_read.game"),
    ] {
        assert_eq!(get(&diff, twins), get(&check, derived), "{twins}");
    }
    assert_eq!(get(&diff, "twins.set_set2_keywords"), "[22,23]");
    assert_eq!(get(&check, "keywords.set.game"), "22");
    assert_eq!(get(&check, "keywords.set2.game"), "23");
}

#[test]
fn cginfo_onmouse_accumulates_group_offset_checks_window_bounds_and_packs_rrggbb() {
    struct FixedSampler;
    impl TextureSampler for FixedSampler {
        fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
            Some(SizeU32 { width: 4, height: 4 })
        }
        fn sample(&mut self, _: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]> {
            Some(match (x, y) {
                (0, 0) => [0x33, 0x22, 0x11, 0x00],
                (1, 1) => [0x66, 0x55, 0x44, 0x80],
                (2, 2) => [0x99, 0x88, 0x77, 0xff],
                _ => [0, 0, 0, 0],
            })
        }
    }
    let params = ["ID", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR", "SET", "SET2"];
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
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(100, 100)));
    apply_cg_named_test(
        &mut state,
        b"G/",
        None,
        &[
            (std::rc::Rc::from("X"), EngineValue::Int(10), false),
            (std::rc::Rc::from("Y"), EngineValue::Int(20), false),
            (std::rc::Rc::from("SX"), EngineValue::Int(40), false),
            (std::rc::Rc::from("SY"), EngineValue::Int(40), false),
            (std::rc::Rc::from("Z"), EngineValue::Int(5), false),
        ],
    );
    apply_cg_named_test(
        &mut state,
        b"G/L",
        None,
        &[
            (std::rc::Rc::from("FILE"), EngineValue::Str(b"img".to_vec()), false),
            (std::rc::Rc::from("X"), EngineValue::Int(5), false),
            (std::rc::Rc::from("Y"), EngineValue::Int(6), false),
            (std::rc::Rc::from("Z"), EngineValue::Int(10), false),
        ],
    );
    let q = |state: &mut GfxState, flag: &str, x: i64, y: i64| {
        let slot = |n: &str| {
            table
                .params("CGINFO")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let args = vec![
            yu_model::event::ArgValue {
                slot: slot("ID"),
                value: Value::Str(b"G/L".to_vec()),
                offset: false,
                compound: 0,
                reference: None,
            },
            yu_model::event::ArgValue {
                slot: slot(flag),
                value: Value::Int(i64::from(flag == "COLOR")),
                offset: false,
                compound: 0,
                reference: None,
            },
            yu_model::event::ArgValue {
                slot: slot("SET"),
                value: Value::Int(x),
                offset: false,
                compound: 0,
                reference: None,
            },
            yu_model::event::ArgValue {
                slot: slot("SET2"),
                value: Value::Int(y),
                offset: false,
                compound: 0,
                reference: None,
            },
        ];
        state.query_info_with("CGINFO", &args, Some(&mut FixedSampler)).unwrap()
    };
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;

    let evidence = evidence!("p0_cginfo_vectors.flat.tsv");
    let expect = |name: &str| int(get(&evidence, &format!("onmouse.{name}.val")));
    assert_eq!(
        q(&mut state, "ONMOUSE", 15, 26),
        Value::Int(expect("onmouse_cursor_15_26_transp"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE2", 15, 26),
        Value::Int(expect("onmouse2_cursor_15_26_transp"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE3", 15, 26),
        Value::Int(expect("onmouse3_cursor_15_26_transp"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE", 16, 27),
        Value::Int(expect("onmouse_override_16_27_semi"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE2", 16, 27),
        Value::Int(expect("onmouse2_override_16_27_semi"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE3", 16, 27),
        Value::Int(expect("onmouse3_override_16_27_semi"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE", 17, 28),
        Value::Int(expect("onmouse_override_17_28_opaque"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE2", 17, 28),
        Value::Int(expect("onmouse2_override_17_28_opaque"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE3", 17, 28),
        Value::Int(expect("onmouse3_override_17_28_opaque"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE", 14, 26),
        Value::Int(expect("onmouse_outside_layer_14_26"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE2", 19, 26),
        Value::Int(expect("onmouse2_outside_layer_19_26"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE", 100, 26),
        Value::Int(expect("onmouse_outside_window_100_26"))
    );
    assert_eq!(
        q(&mut state, "ONMOUSE", -1, 26),
        Value::Int(expect("onmouse_neg_window_-1_26"))
    );
    assert_eq!(q(&mut state, "COLOR", 1, 1), Value::Int(0x665544));
    fn layer_of(state: &mut GfxState) -> &mut Layer {
        Rc::make_mut(
            &mut state
                .tree
                .nodes
                .get_mut(&path::normalize(b"G/L", None, false).path)
                .expect("layer")
                .layer,
        )
    }
    layer_of(&mut state).visible = false;
    assert_eq!(
        q(&mut state, "ONMOUSE2", 17, 28),
        Value::Int(int(get(&evidence, "onmouse.onmouse2_when_E0")))
    );
    layer_of(&mut state).visible = true;
    layer_of(&mut state).alpha = 0;
    assert_eq!(
        q(&mut state, "ONMOUSE2", 17, 28),
        Value::Int(int(get(&evidence, "onmouse.onmouse2_when_A0")))
    );
}
