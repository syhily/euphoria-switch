use yu_gfx::error;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::TextureRef;
use yu_gfx::path;
use yu_gfx::state::GfxConfig;
use yu_gfx::state::GfxState;
use yu_gfx::table::ParamTable;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;
use yu_test_support::repo_str;

use crate::support::apply_cg_named_test;

#[test]
fn cgact_implicit_layers_match_the_engine() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::rows;

    let cgact_slots: [(&str, u8); 17] = [
        ("ID", 0),
        ("ID2", 1),
        ("ID3", 2),
        ("ID4", 3),
        ("SET", 5),
        ("SX", 12),
        ("SY", 13),
        ("SIZE", 20),
        ("MERGE", 30),
        ("RESIZE", 37),
        ("VERTICAL", 40),
        ("HORIZONTAL", 41),
        ("REVERSE", 51),
        ("RECTPAINT2", 53),
        ("COPY", 58),
        ("COPY2", 59),
        ("SWAP", 60),
    ];
    let named = |slot: u8| -> Box<str> {
        cgact_slots
            .iter()
            .find(|(_, s)| *s == slot)
            .map_or_else(|| format!("@{slot}").into(), |(n, _)| (*n).into())
    };
    let is_text = |slot: u8| slot < 4;
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::script::yscm::Command {
                name: "CGACT".into(),
                argc: 61,
                args: (0..61u8)
                    .map(|slot| yu_format::script::yscm::Arg {
                        name: named(slot),
                        flag: u8::from(is_text(slot)),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let parse_args = |text: &str| -> Vec<yu_model::event::ArgValue> {
        text.trim_matches(|c| c == '[' || c == ']')
            .split("],[")
            .map(|item| {
                let mut parts = item.splitn(2, ',');
                let slot: u8 = parts.next().unwrap().parse().unwrap();
                let raw = parts.next().unwrap();
                let value = if let Some(text) = raw.strip_prefix('"') {
                    Value::Str(text.trim_matches('"').as_bytes().to_vec())
                } else {
                    Value::Int(raw.parse().unwrap())
                };
                yu_model::event::ArgValue::new(slot, value)
            })
            .collect()
    };
    let mut cases = 0;
    for text in [
        repo_str!("/reverse/evidence/cgact_implicit_vectors.flat.tsv"),
        repo_str!("/reverse/evidence/cgact_implicit_vectors_game.flat.tsv"),
    ] {
        let evidence = rows(text);
        let names = evidence
            .iter()
            .filter_map(|(path, _)| path.strip_suffix(".created"))
            .map(str::to_owned)
            .collect::<Vec<_>>();
        assert_eq!(names.len(), 20, "{names:?}");
        for case in names {
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1024, 768)));
            let src = LayerId::new(b":/W0/SRC");
            state.create_image(
                &src,
                TextureRef::SolidBlack1x1,
                Some(yu_gfx::layer::SizeU32 {
                    width: 575,
                    height: 768,
                }),
            );
            state.on_event(
                &(VmEvent::DomainCall {
                    frame: 0,
                    domain: Domain::Graphics,
                    name: "CGACT".into(),
                    args: parse_args(get(&evidence, &format!("{case}.args"))),
                    script: None,
                    pc: None,
                }),
            );
            let new = LayerId::new(b":/W0/NEW");
            let created = get(&evidence, &format!("{case}.created")) == "true";
            assert_eq!(
                state.tree.nodes.contains_key(&new),
                created,
                "{case}: created {}",
                state.tree.nodes.contains_key(&new)
            );
            if created {
                let layer = &state.tree.nodes[&new].layer;
                assert_eq!(layer.z, 1, "{case}: z");
                assert_eq!(
                    get(&evidence, &format!("{case}.layer.z")).parse::<i64>().unwrap(),
                    layer.z,
                    "{case}: evidence z"
                );
                assert_eq!(layer.alpha, 256, "{case}: alpha");
                assert_eq!(
                    get(&evidence, &format!("{case}.layer.alpha")).parse::<i16>().unwrap(),
                    layer.alpha,
                    "{case}: evidence alpha"
                );
                assert!(layer.visible, "{case}: visible");
                assert_eq!(get(&evidence, &format!("{case}.layer.visible")), "1", "{case}");
                if case.starts_with("COPY") || case == "SIZE.ID2" {
                    let size = state.layer_surface_size(&new);
                    assert!(
                        matches!(
                            size,
                            None | Some(yu_gfx::layer::SizeU32 { width: 1, height: 1 })
                                | Some(yu_gfx::layer::SizeU32 { width: 4, height: 4 })
                                | Some(yu_gfx::layer::SizeU32 {
                                    width: 575,
                                    height: 768
                                })
                        ),
                        "{case}: the implicit target carries its frozen size once its source has pixels: {size:?}"
                    );
                } else if case != "RESIZE.ID2" {
                    let size = state
                        .layer_surface_size(&new)
                        .unwrap_or(yu_gfx::layer::SizeU32 { width: 1, height: 1 });
                    assert_eq!(
                        (
                            get(&evidence, &format!("{case}.layer.w")).parse::<u32>().unwrap(),
                            get(&evidence, &format!("{case}.layer.h")).parse::<u32>().unwrap()
                        ),
                        (size.width, size.height),
                        "{case}: evidence size"
                    );
                }
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 40);
    let diff = evidence!("cgact_implicit_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "20");
    assert_eq!(get(&diff, "compared_cases"), "20");
    for (path, value) in &diff {
        if path.ends_with(".identical") {
            assert_eq!(value, "true", "{path}");
        }
    }
}

#[test]
fn space_in_id_is_the_classifier_error() {
    let mut state = crate::support::state();
    state.create_group(&path::normalize(b"W0/", None, true).path);
    let params = |file: &[u8]| {
        vec![
            (std::rc::Rc::from("FILE"), EngineValue::Str(file.to_vec()), false),
            (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
            (std::rc::Rc::from("E"), EngineValue::Int(1), false),
        ]
    };
    for id in [b"W0/CG 1".as_slice(), b"W0/ ", b"a b/c"] {
        apply_cg_named_test(&mut state, id, None, &params(b""));
        let path = path::normalize(id, None, false).path;
        assert!(!state.tree.nodes.contains_key(&path), "{id:?}");
    }
    let errors: Vec<_> = state
        .diag
        .diags
        .values()
        .filter(|d| d.code == error::code::LAYER_INVALID_ID)
        .collect();
    assert_eq!(errors.len(), 3, "{:?}", state.diag.diags.keys());
    assert!(errors.iter().all(|d| d.count == 1));
    for id in [b"W0/\x81 ".as_slice(), b"CG 1"] {
        apply_cg_named_test(&mut state, id, None, &params(b""));
        let path = path::normalize(id, None, false).path;
        assert!(state.tree.nodes.contains_key(&path), "{id:?}");
    }
}
