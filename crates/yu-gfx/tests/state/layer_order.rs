use std::rc::Rc;

use yu_gfx::frame::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::state::GfxState;
use yu_gfx::state::config::GfxConfig;
use yu_gfx::state::frame::ProbeCache;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

use crate::support::add;
use crate::support::apply_cg_named_test;
use crate::support::screen_layer_ids;
use crate::support::state;

#[test]
fn zz_probe_es53back_z() {
    use yu_model::event::ArgValue;
    use yu_model::event::Domain;
    use yu_model::event::VmEvent;

    let cg_args: Vec<&str> = "ID E A X Y Z SX SY TSX TSY MIPMAP TEX DXBUF DXDRAW FX FY FBX FBY FRX FRY FRZ FCX FCY FSD FMD FQU FID F REMALLOC FILE RID MID MFILE T TID TA MODE CASH LINT LINT2".split(' ').collect();
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::script::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::script::yscm::Command {
                name: "CG".into(),
                argc: cg_args.len() as u8,
                args: cg_args
                    .iter()
                    .map(|n| yu_format::script::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(*n == "ID" || *n == "FILE"),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::script::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let mut state = GfxState::new(table, GfxConfig::new(Viewport::new(1024, 768)));
    state.on_event(
        &(VmEvent::DomainCall {
            frame: 0,
            domain: Domain::Graphics,
            name: "CG".into(),
            args: vec![
                ArgValue::new(0, Value::Str(b"ES.53BACK".to_vec())),
                ArgValue::new(5, Value::Int(1)),
                ArgValue::new(1, Value::Int(1)),
                ArgValue::new(29, Value::Str(Vec::new())),
            ],
            script: Some(9),
            pc: Some(90),
        }),
    );
    let before = state.layer(&LayerId::new(b":/W0/ES.53BACK")).unwrap().z;
    eprintln!("ZZ before={before}");
    let args = vec![
        ArgValue::new(0, Value::Str(b"ES.53BACK".to_vec())),
        ArgValue::new(5, Value::Float(9.9e9)),
        ArgValue::new(3, Value::Int(9999)),
        ArgValue::new(4, Value::Int(0)),
        ArgValue::new(6, Value::Int(256)),
        ArgValue::new(7, Value::Int(768)),
        ArgValue::new(29, Value::Str(Vec::new())),
    ];
    state.on_event(
        &(VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CG".into(),
            args,
            script: Some(9),
            pc: Some(100),
        }),
    );
    let layer = state.layer(&LayerId::new(b":/W0/ES.53BACK")).expect("layer");
    eprintln!(
        "ZZ z={} x={} y={} w={:?} alpha_aware={}",
        layer.z,
        layer.transform.x,
        layer.transform.y,
        layer.image_size(),
        layer.alpha_aware
    );
    assert_eq!(layer.z, 9900000000);
}

#[test]
fn hidden_setting_layers_reuse_order_and_remain_addressable() {
    let mut state = state();
    let shown = add(&mut state, "SHOWN", 256, 1);
    let hidden = add(&mut state, "HIDDEN", 0, 0);
    let parent = state.nodes[&hidden].parent.clone().unwrap();
    let _ = state.frame();
    let order = state.child_order(&state.nodes[&parent]);
    let mut probe = ProbeCache::default();
    let children = state.sorted_children(Some(&parent), &mut probe);
    assert_eq!(children.as_ref(), std::slice::from_ref(&shown));
    assert!(std::rc::Rc::ptr_eq(&order, &state.child_order(&state.nodes[&parent])));
    state.set_layer_asset(&hidden, b"test".to_vec(), SizeU32 { width: 8, height: 8 });
    assert!(state.child_order(&state.nodes[&parent]).contains(&hidden));
    assert!(state.frame().layers.iter().any(|l| l.id == hidden));
}

#[test]
fn z_change_reorders_cached_children() {
    let mut state = state();
    let a = add(&mut state, "A", 256, 0);
    let b = add(&mut state, "B", 256, 1);
    let c = add(&mut state, "C", 256, 2);
    assert_eq!(
        screen_layer_ids(&state.frame()),
        vec![a.display(), b.display(), c.display()]
    );

    Rc::make_mut(&mut state.nodes.get_mut(&b).expect("layer").layer).z = 10;
    state.invalidate_order(&b);
    assert_eq!(
        screen_layer_ids(&state.frame()),
        vec![a.display(), c.display(), b.display()],
        "after a Z change it reorders by the new order"
    );
}

#[test]
fn cg_z_update_reinserts_at_tail_of_target_z_bucket() {
    use yu_test_support::evidence::get;

    for evidence in [
        evidence!("render_compositor_vectors.flat.tsv"),
        evidence!("render_compositor_vectors_game.flat.tsv"),
    ] {
        let base = "r1_z_order_and_reinsert";
        let order = |path: &str| -> Vec<(String, i64)> {
            let text = get(&evidence, &format!("{base}.{path}"));
            let mut pairs = Vec::new();
            let mut name = String::new();
            let mut number = String::new();
            let mut in_name = false;
            for ch in text.chars() {
                match ch {
                    '"' => {
                        if in_name {
                            in_name = false;
                        } else {
                            in_name = true;
                            name.clear();
                        }
                    }
                    _ if in_name => name.push(ch),
                    '-' | '0'..='9' => number.push(ch),
                    ',' | ']' if !number.is_empty() => {
                        pairs.push((name.clone(), number.parse().expect("z")));
                        number.clear();
                    }
                    _ => {}
                }
            }
            pairs
        };
        let names =
            |pairs: &[(String, i64)]| -> Vec<String> { pairs.iter().map(|(name, _)| format!(":/W0/{name}")).collect() };
        let mut state = state();
        for (name, z) in order("ascending_order") {
            add(&mut state, &name, 256, z);
        }
        let drawn: Vec<String> = get(&evidence, &format!("{base}.ascending_drawn"))
            .split('"')
            .filter(|cell| !cell.trim().is_empty() && !cell.contains(',') && !cell.contains('[') && !cell.contains(']'))
            .map(|name| format!(":/W0/{name}"))
            .collect();
        assert_eq!(screen_layer_ids(&state.frame()), drawn, "siblings ascend in Z");
        let mut state = crate::support::state();
        for (name, z) in order("before_reinsert") {
            add(&mut state, &name, 256, z);
        }
        assert_eq!(screen_layer_ids(&state.frame()), names(&order("before_reinsert")));
        apply_cg_named_test(
            &mut state,
            b"A",
            None,
            &[(std::rc::Rc::from("Z"), EngineValue::Int(20), false)],
        );
        assert_eq!(
            screen_layer_ids(&state.frame()),
            names(&order("after_z_change_to_20")),
            "moving A into Z=20 places it at the tail, matching 0x429ecc -> 0x457c44"
        );
        apply_cg_named_test(
            &mut state,
            b"B",
            None,
            &[(std::rc::Rc::from("Z"), EngineValue::Int(20), false)],
        );
        assert_eq!(
            screen_layer_ids(&state.frame()),
            names(&order("after_same_z_reassign")),
            "re-assigning B to its existing Z=20 moves it to the tail"
        );
        let before = state.frame();
        apply_cg_named_test(
            &mut state,
            b"B",
            None,
            &[(std::rc::Rc::from("Z"), EngineValue::Int(20), false)],
        );
        let after = state.frame();
        assert!(
            before.same_output(&after),
            "re-assigning the tail layer to its own Z leaves frame output unchanged"
        );
        let mut extreme = crate::support::state();
        for (name, z) in [("lo", i64::MIN), ("mid", 0), ("hi", i64::MAX)] {
            add(&mut extreme, name, 256, z);
        }
        let drawn: Vec<String> = get(&evidence, &format!("{base}.extreme_i64_drawn"))
            .trim_matches(|c| c == '[' || c == ']')
            .split(',')
            .map(|name| format!(":/W0/{}", name.trim().trim_matches('"')))
            .collect();
        assert_eq!(screen_layer_ids(&extreme.frame()), drawn);
    }
}
