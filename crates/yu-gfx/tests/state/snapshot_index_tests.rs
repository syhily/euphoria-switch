use std::sync::Arc;

use yu_gfx::error;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::CopyId;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::LayerKind;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::op::ImageAction;
use yu_gfx::op::ImageOp;
use yu_gfx::op::OpStatus;
use yu_gfx::path;
use yu_gfx::state::*;
use yu_gfx::table::ParamTable;
use yu_model::event::ArgValue;
use yu_model::event::Domain;
use yu_model::event::VmEvent;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;
use yu_test_support::repo_str;

pub(super) fn state() -> GfxState {
    let table = yu_format::script::yscm::CommandTable {
        version: 495,
        commands: Vec::new(),
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
}

pub fn snapshot_image_op(seq: u64, source: &LayerId, snapshot: CopyId) -> ImageOp {
    ImageOp {
        seq,
        source: source.clone(),
        source2: None,
        source3: None,
        target: None,
        source_texture: Some(TextureRef::Snapshot(snapshot)),
        target_base: None,
        texts: Vec::new(),
        texts_signature: 0,
        action: ImageAction::Merge,
        set: None,
        set2: None,
        set_str: None,
        sx: None,
        sy: None,
        x: None,
        y: None,
        x2: None,
        y2: None,
        region_from_fixed: false,
        alpha_aware: false,
        source_alpha: 256,
        target_alpha: 256,
        resize_base: None,
        status: OpStatus::Executable,
    }
}

#[test]
fn trace_command_rows_follow_the_command_targets() {
    let mut state = state();
    let a = LayerId::new(b":/W0/A".to_vec());
    let numbered = LayerId::new(b":/W0/es.BT.NO.7".to_vec());
    state.create_image(&a, TextureRef::SolidBlack1x1, None);
    state.create_image(&numbered, TextureRef::SolidBlack1x1, None);
    let arg = |slot: u8, text: &str| ArgValue::new(slot, Value::Str(text.as_bytes().to_vec()));
    let snapshot_row = |state: &GfxState, path: &str| {
        let text = state.trace_snapshot();
        let start = text.find(&format!("[\"{path}\"")).unwrap();
        let mut depth = 0usize;
        let mut end = text.len();
        for (i, ch) in text[start..].char_indices() {
            if ch == '[' {
                depth += 1;
            } else if ch == ']' {
                depth -= 1;
                if depth == 0 {
                    end = start + i + 1;
                    break;
                }
            }
        }
        text[start..end].to_string()
    };
    let rows = state.trace_command_rows("CG", &[arg(0, "A")], None);
    let expected = snapshot_row(&state, ":/W0/A");
    assert_eq!(rows, format!("[{expected}]"));
    assert_eq!(state.trace_command_rows("CGEND", &[arg(0, "ZZZ")], None), "[null]");
    let both = state.trace_command_rows("CGACT", &[arg(0, "A"), arg(1, "ZZZ")], None);
    assert_eq!(both, format!("[{expected},null]"));
    let direct = state.trace_command_rows("CG", &[], Some((b"es.BT.NO", Some(7))));
    assert_eq!(direct, format!("[{}]", snapshot_row(&state, ":/W0/es.BT.NO.7")));
    assert_eq!(state.trace_command_rows("FONT", &[arg(0, "A")], None), "null");
}

#[test]
fn trace_state_snapshot_carries_layers_text_and_buffer_digest() {
    let mut state = state();
    let id = path::normalize(b"A", None, false).path;
    state.create_image(&id, TextureRef::SolidBlack1x1, None);
    let layer = std::sync::Arc::make_mut(&mut state.nodes.get_mut(&id).unwrap().layer);
    layer.kind = LayerKind::Image {
        size: Some(SizeU32 { width: 1, height: 1 }),
    };
    layer.fill = Some([1, 2, 3, 4]);
    state.style.color = 0x112233;
    let text = state.trace_state_snapshot();
    assert!(text.starts_with("{\"layers\":["), "{text}");
    assert!(text.contains("\"text\":{\"size_x\":20,\"size_y\":20,\"color\":1122867,\"color2\":16777215,\"bold\":0,\"antialias\":1,\"draw_mode\":0,\"gradation\":1,\"rotation\":0}"), "{text}");
    assert!(
        text.contains(
            "\":/W0/A\":{\"w\":1,\"h\":1,\"hash\":\"9f64a747e1b97f131fabb6b447296c9b6f0201e79fb3c5356e6c77e89b6a806a\"}"
        ),
        "{text}"
    );
    assert!(text.ends_with("}}"), "{text}");
}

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
            let src = LayerId::new(b":/W0/SRC".to_vec());
            state.create_image(
                &src,
                TextureRef::SolidBlack1x1,
                Some(yu_gfx::layer::SizeU32 {
                    width: 575,
                    height: 768,
                }),
            );
            state.consume_events(&[VmEvent::DomainCall {
                frame: 0,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args: parse_args(get(&evidence, &format!("{case}.args"))),
                script: None,
                pc: None,
            }]);
            let new = LayerId::new(b":/W0/NEW".to_vec());
            let created = get(&evidence, &format!("{case}.created")) == "true";
            assert_eq!(
                state.nodes.contains_key(&new),
                created,
                "{case}: created {}",
                state.nodes.contains_key(&new)
            );
            if created {
                let layer = &state.nodes[&new].layer;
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
                if case != "RESIZE.ID2" {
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
fn resize_into_id2_matches_the_engine() {
    use yu_test_support::evidence::children;
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::ints;
    use yu_test_support::evidence::rows;
    let named: [(&str, u8); 9] = [
        ("ID", 0),
        ("ID2", 1),
        ("X", 8),
        ("Y", 9),
        ("X2", 10),
        ("Y2", 11),
        ("SX", 12),
        ("SY", 13),
        ("RESIZE", 37),
    ];
    let cg_named: [(&str, u8); 6] = [("ID", 0), ("E", 1), ("Z", 5), ("SX", 6), ("SY", 7), ("FILE", 29)];
    let command = |name: &str, argc: u8, named: &[(&str, u8)]| yu_format::script::yscm::Command {
        name: name.into(),
        argc,
        args: (0..argc)
            .map(|slot| yu_format::script::yscm::Arg {
                name: named
                    .iter()
                    .find(|(_, s)| *s == slot)
                    .map_or_else(|| format!("@{slot}").into(), |(n, _)| (*n).into()),
                flag: u8::from(named.iter().any(|(n, _)| *n == "FILE") && slot == 29),
                kind: 0,
            })
            .collect(),
    };
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![command("CG", 38, &cg_named), command("CGACT", 61, &named)],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let parse_args = |text: &str| -> Vec<yu_model::event::ArgValue> {
        text.trim_matches(|c| c == '[' || c == ']')
            .split("],[")
            .filter(|item| !item.is_empty())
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
        repo_str!("/reverse/evidence/resize_id2_vectors.flat.tsv"),
        repo_str!("/reverse/evidence/resize_id2_vectors_game.flat.tsv"),
    ] {
        let evidence = rows(text);
        for case in ["R1", "R2", "R3", "R4", "R5", "R6", "R7", "R8", "R9"] {
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1024, 768)));
            let (w, h) = (
                get(&evidence, &format!("{case}.source.layer.w"))
                    .parse::<u32>()
                    .unwrap(),
                get(&evidence, &format!("{case}.source.layer.h"))
                    .parse::<u32>()
                    .unwrap(),
            );
            let src = LayerId::new(b":/W0/SRC".to_vec());
            let new = LayerId::new(b":/W0/NEW".to_vec());
            let assets = yu_gfx::ResidentAssets::default();
            let key: std::rc::Rc<[u8]> = std::rc::Rc::from(b"tip_c01.png".as_slice());
            let pixels = std::rc::Rc::new(yu_gfx::surface::Texture {
                width: w,
                height: h,
                rgba: (0..w as usize * h as usize)
                    .flat_map(|n| [(n % w as usize) as u8, (n / w as usize) as u8, 7, 200])
                    .collect(),
            });
            assets.publish(key.clone(), &pixels);
            assets.set_alpha_channel(key.clone(), true);
            state.set_resident_assets(assets);
            state.create_image(
                &src,
                TextureRef::Asset(key.to_vec()),
                Some(yu_gfx::layer::SizeU32 { width: w, height: h }),
            );
            {
                let node = state.nodes.get_mut(&src).unwrap();
                let layer = Arc::make_mut(&mut node.layer);
                layer.z = 9;
            }
            for pre in children(&evidence, &format!("{case}.pre")) {
                let path = format!("{case}.pre.{pre}");
                let name = get(&evidence, &format!("{path}.command")).trim_matches('"');
                state.consume_events(&[VmEvent::DomainCall {
                    frame: 0,
                    domain: Domain::Graphics,
                    name: name.into(),
                    args: parse_args(get(&evidence, &format!("{path}.args"))),
                    script: None,
                    pc: None,
                }]);
            }
            assert_eq!(
                state.nodes.contains_key(&new),
                get(&evidence, &format!("{case}.existed_before")) == "true",
                "{case}: existed before"
            );
            state.consume_events(&[VmEvent::DomainCall {
                frame: 0,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args: parse_args(get(&evidence, &format!("{case}.args"))),
                script: None,
                pc: None,
            }]);
            assert!(
                state
                    .diagnostics()
                    .iter()
                    .all(|d| matches!(d.severity, "Info" | "Verbose")),
                "{case}: {:?}",
                state.diagnostics()
            );
            assert_eq!(
                state.nodes.contains_key(&new),
                get(&evidence, &format!("{case}.created")) == "true",
                "{case}: created"
            );
            let target = if get(&evidence, &format!("{case}.target")).trim_matches('"') == "NEW" {
                &new
            } else {
                &src
            };
            let layer = &state.nodes[target].layer;
            assert_eq!(
                layer.z,
                get(&evidence, &format!("{case}.layer.z")).parse::<i64>().unwrap(),
                "{case}: z"
            );
            assert_eq!(layer.alpha, 256, "{case}: alpha");
            assert!(layer.visible, "{case}: visible");
            assert_eq!(
                u8::from(layer.alpha_aware),
                get(&evidence, &format!("{case}.layer.flag7e")).parse::<u8>().unwrap(),
                "{case}: flag7e"
            );
            let size = state.layer_surface_size(target).expect("target size");
            assert_eq!(
                (size.width, size.height),
                (
                    get(&evidence, &format!("{case}.layer.w")).parse::<u32>().unwrap(),
                    get(&evidence, &format!("{case}.layer.h")).parse::<u32>().unwrap()
                ),
                "{case}: size"
            );
            let deltas: Vec<i64> = ints(get(&evidence, &format!("{case}.resize_kernel_calls")));
            let (dx, dy) = (deltas[0], deltas[2]);
            let surface = state.layer_surface(target).expect("frozen target");
            let (sx, sy) = ((-dx).max(0), (-dy).max(0));
            let (px, py) = (dx.max(0) + sx, dy.max(0) + sy);
            assert_eq!(
                surface.pixel(px, py),
                Some([sx as u8, sy as u8, 7, 200]),
                "{case}: retained rectangle origin"
            );
            if dx > 0 || dy > 0 {
                assert_eq!(
                    surface.pixel(dx.max(0) - 1, dy.max(0)),
                    Some([128, 128, 128, 0]),
                    "{case}: expanded border fill"
                );
            }
            cases += 1;
        }
    }
    assert_eq!(cases, 18);
    let diff = evidence!("resize_id2_vectors_game_diff.flat.tsv");
    for (path, value) in &diff {
        if path.ends_with(".identical") {
            assert_eq!(value, "true", "{path}");
        }
    }
}

#[test]
fn space_in_id_is_the_classifier_error() {
    let mut state = state();
    state.create_group(&path::normalize(b"W0/", None, true).path);
    let params = |file: &[u8]| {
        vec![
            (std::rc::Rc::from("FILE"), EngineValue::Str(file.to_vec()), false),
            (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
            (std::rc::Rc::from("E"), EngineValue::Int(1), false),
        ]
    };
    for id in [b"W0/CG 1".as_slice(), b"W0/ ", b"a b/c"] {
        state.apply_cg_resolved(id, None, &params(b""));
        let path = path::normalize(id, None, false).path;
        assert!(!state.nodes.contains_key(&path), "{id:?}");
    }
    let errors: Vec<_> = state
        .diags
        .values()
        .filter(|d| d.code == error::code::LAYER_INVALID_ID)
        .collect();
    assert_eq!(errors.len(), 3, "{:?}", state.diags.keys());
    assert!(errors.iter().all(|d| d.count == 1));
    for id in [b"W0/\x81 ".as_slice(), b"CG 1"] {
        state.apply_cg_resolved(id, None, &params(b""));
        let path = path::normalize(id, None, false).path;
        assert!(state.nodes.contains_key(&path), "{id:?}");
    }
}
