use std::sync::Arc;
use yu_gfx::frame::{CompositorFrame, TextureFilter, Viewport, WindowState};
use yu_gfx::layer::{
    BlendMode, CopyId, EngineValue, Layer, LayerId, LayerKind, SizeU32, TextureRef,
};
use yu_gfx::op::{CopyKind, CopyRegion, CopySource, Op};
use yu_gfx::pass::PassTarget;
use yu_gfx::state::config::GfxConfig;
use yu_gfx::state::frame::{ProbeCache, TextureSampler};
use yu_gfx::state::node::FrozenVersion;
use yu_gfx::state::*;
use yu_gfx::table::ParamTable;
use yu_gfx::{error, path};
use yu_model::event::{ArgValue, Domain, VmEvent};
use yu_model::tables::YscmTable;
use yu_model::value::Value;
use yu_test_support::evidence;

fn state() -> GfxState {
    let table = yu_format::yscm::CommandTable {
        version: 495,
        commands: Vec::new(),
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    GfxState::new(params, GfxConfig::new(Viewport::new(1024, 768)))
}

fn add(state: &mut GfxState, name: &str, alpha: i16, z: i64) -> LayerId {
    let id = LayerId::new(format!(":/W0/{name}").into_bytes());
    state.create_image(
        &id,
        TextureRef::SolidBlack1x1,
        Some(SizeU32 {
            width: 8,
            height: 8,
        }),
    );
    let layer = Arc::make_mut(&mut state.nodes.get_mut(&id).expect("layer").layer);
    layer.alpha = alpha;
    layer.z = z;
    state.invalidate_order(&id);
    id
}

#[test]
fn missing_cg_property_writes_do_not_create_layers() {
    let mut state = state();
    let before = state.nodes.len();
    for (index, name) in ["E", "A", "X", "Y", "Z", "MODE"].into_iter().enumerate() {
        let raw = format!("MISSING{index}");
        state.apply_cg_resolved(
            raw.as_bytes(),
            None,
            &[(std::rc::Rc::from(name), EngineValue::Int(0), false)],
        );
        let path = path::normalize(raw.as_bytes(), None, false).path;
        assert!(!state.nodes.contains_key(&path), "{name} created {raw}");
    }
    assert_eq!(state.nodes.len(), before);
}

#[test]
fn empty_file_still_creates_a_layer() {
    let mut state = state();
    state.apply_cg_resolved(
        b"EMPTY",
        None,
        &[
            (
                std::rc::Rc::from("FILE"),
                EngineValue::Str(Vec::new()),
                false,
            ),
            (std::rc::Rc::from("E"), EngineValue::Int(1), false),
            (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
        ],
    );
    let path = path::normalize(b"EMPTY", None, false).path;
    let layer = state.layer(&path).expect("FILE='' creates the layer");
    assert!(matches!(layer.texture, TextureRef::SolidBlack1x1));
    assert_eq!(
        layer.image_size(),
        Some(SizeU32 {
            width: 1,
            height: 1
        })
    );
    assert_eq!(layer.fill, Some([128, 128, 128, 0]));
}

fn screen_layer_ids(frame: &CompositorFrame) -> Vec<String> {
    let screen = frame
        .passes
        .iter()
        .find(|p| p.target == PassTarget::Screen)
        .expect("the screen pass");
    screen
        .ops
        .iter()
        .filter_map(|op| match op {
            Op::Layer(layer) => Some(layer.id.display()),
            _ => None,
        })
        .collect()
}

#[test]
fn root_order_tracks_removal_recreation_and_hidden_leaves() {
    let mut state = state();
    let root = LayerId::new(b":/OVERLAY");
    let roots = |s: &GfxState| {
        s.sorted_children(None, &mut ProbeCache::default())
            .iter()
            .map(|id| (*id).clone())
            .collect::<Vec<_>>()
    };
    let initial = roots(&state);
    state.create_group(&root);
    assert!(roots(&state).contains(&root));
    state.remove_subtree(&root);
    assert_eq!(roots(&state), initial);
    state.create_image(&root, TextureRef::SolidBlack1x1, None);
    Arc::make_mut(&mut state.nodes.get_mut(&root).unwrap().layer).alpha = 0;
    assert_eq!(roots(&state), initial);
    Arc::make_mut(&mut state.nodes.get_mut(&root).unwrap().layer).alpha = 256;
    assert!(roots(&state).contains(&root));
}

#[test]
fn snapshot_replay_keeps_referenced_layers_in_draw_order() {
    let mut state = state();
    let top = add(&mut state, "A", 256, 2);
    let hidden = add(&mut state, "HIDDEN", 0, 1);
    let bottom = add(&mut state, "Z", 256, 0);
    let snapshot = state.capture_screen_snapshot().unwrap();
    assert!(snapshot.layers.iter().any(|l| l.id == hidden));
    let replay = snapshot.replay_layers();
    assert_eq!(
        replay.iter().map(|l| &l.id).collect::<Vec<_>>(),
        [&bottom, &top]
    );
    assert!(replay
        .iter()
        .all(|l| Arc::ptr_eq(l, &state.nodes[&l.id].layer)));
}

#[test]
fn alpha_zero_leaf_is_not_drawn_until_revealed() {
    let mut state = state();
    let shown = add(&mut state, "SHOWN", 256, 0);
    let hidden = add(&mut state, "HIDDEN", 0, 1);

    let frame = state.frame();
    let ops = screen_layer_ids(&frame);
    assert!(
        ops.contains(&shown.display()),
        "visible layers should be on screen: {ops:?}"
    );
    assert!(
        !ops.contains(&hidden.display()),
        "an A=0 empty leaf must not emit draw ops: {ops:?}"
    );
    assert!(
        !frame.layers.iter().any(|l| l.id == hidden),
        "an A=0 unreferenced empty leaf does not enter the frame state table"
    );
    assert!(frame.layers.iter().any(|l| l.id == shown));

    Arc::make_mut(&mut state.nodes.get_mut(&hidden).expect("layer").layer).alpha = 256;
    state.invalidate_order(&hidden);
    let frame = state.frame();
    let ops = screen_layer_ids(&frame);
    assert_eq!(
        ops,
        vec![shown.display(), hidden.display()],
        "after display it sorts after visible layers by (z, seq)"
    );
}

#[test]
fn unsized_set_is_never_composed() {
    use yu_test_support::evidence::{get, int, ints};
    let sdk = evidence!("unsized_set_vectors.flat.tsv");
    let game = evidence!("unsized_set_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("unsized_set_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "14");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(
        get(&diff, "twins.cginfo"),
        get(&check, "derived.cginfo_handler.game")
    );
    assert_eq!(
        get(&diff, "twins.lookup"),
        get(&check, "code.lookup.generated")
    );
    assert_eq!(get(&diff, "twins.cg"), get(&check, "handlers.1.game"));
    for case in ["unsized", "explicit_0x0", "unsized_e0", "unsized_a128"] {
        let base = format!("{case}.");
        assert_eq!(int(get(&sdk, &format!("{base}pixels.red"))), 0, "{case}");
        assert_eq!(int(get(&sdk, &format!("{base}pixels.green"))), 16, "{case}");
        assert_eq!(
            get(&sdk, &format!("{base}jobs.0.child")),
            "\"BG\"",
            "{case}"
        );
        assert!(
            !sdk.iter().any(|(k, _)| k == &format!("{base}jobs.1.job")),
            "{case}: no job for the set or its child"
        );
    }
    assert_eq!(get(&sdk, "sized_4x4.jobs.0.child"), "\"A\"");
    assert_eq!(get(&sdk, "sized_4x4.jobs.1.child"), "\"G\"");
    assert_eq!(int(get(&sdk, "sized_4x4.pixels.red")), 4);
    assert_eq!(ints(get(&sdk, "sized_2x2_child_1_1.jobs.1.dst_xy")), [1, 1]);
    assert_eq!(int(get(&sdk, "sized_2x2_child_1_1.pixels.red")), 1);
    assert_eq!(get(&sdk, "sized_2x2_child_outside.jobs.0.child"), "\"BG\"");
    assert_eq!(get(&sdk, "sized_2x2_child_outside.jobs.1.child"), "\"G\"");
    assert_eq!(ints(get(&sdk, "cginfo.unsized_sx.let")), [0]);
    assert_eq!(ints(get(&sdk, "cginfo.unsized_sy.let")), [0]);
    assert_eq!(ints(get(&sdk, "cginfo.sized_sx.let")), [2]);
    assert_eq!(ints(get(&sdk, "cginfo.sized_sy.let")), [3]);
    assert_eq!(int(get(&sdk, "copy2_from_unsized.d_w")), 2);
    assert_eq!(int(get(&sdk, "copy2_from_unsized.d_h")), 2);
    assert_eq!(int(get(&sdk, "child_of_missing_set.ret")), 4294967295);
    assert_eq!(
        ints(get(&sdk, "child_of_missing_set.errors")),
        [100230, 100240]
    );
    assert_eq!(int(get(&sdk, "child_of_missing_set.root_children")), 0);
    for name in [
        "no_params",
        "z_only",
        "sx_sy_no_z",
        "z_sx_no_sy",
        "z_sy_no_sx",
    ] {
        assert_eq!(
            get(&sdk, &format!("cg_group_creation.{name}.group.exists")),
            "false",
            "{name}: a group needs Z, SX and SY"
        );
    }
    for (name, w, h) in [
        ("z_sx_sy", 2, 2),
        ("z_sx0_sy0", 0, 0),
        ("z_sx0_sy2", 0, 2),
        ("z_sx2_sy0", 2, 0),
    ] {
        let base = format!("cg_group_creation.{name}");
        assert_eq!(get(&sdk, &format!("{base}.group.exists")), "true", "{name}");
        assert_eq!(int(get(&sdk, &format!("{base}.group.w"))), w, "{name}");
        assert_eq!(int(get(&sdk, &format!("{base}.group.h"))), h, "{name}");
    }
    for name in ["file_empty", "file_image", "rid"] {
        let base = format!("cg_group_rejected.{name}");
        assert_eq!(int(get(&sdk, &format!("{base}.ret"))), 4294967295, "{name}");
        assert_eq!(
            ints(get(&sdk, &format!("{base}.errors"))),
            [101280],
            "{name}"
        );
        assert_eq!(
            get(&sdk, &format!("{base}.group.exists")),
            "false",
            "{name}"
        );
    }
    assert_eq!(
        ints(get(&sdk, "child_missing_parent.missing_set_with_z.errors")),
        [100230, 100230]
    );
    assert_eq!(
        int(get(&sdk, "child_missing_parent.missing_set_with_z.layers")),
        0
    );
    assert_eq!(
        ints(get(&sdk, "child_missing_parent.parent_is_image.errors")),
        [100230, 100230]
    );
    assert_eq!(
        get(&sdk, "child_missing_parent.parent_is_image.child_exists"),
        "false"
    );
    for name in ["0x0", "0x2", "2x0", "no_sx_sy"] {
        let base = format!("cg_created_cases.{name}");
        assert_eq!(
            int(get(&sdk, &format!("{base}.pixels.green"))),
            16,
            "{name}"
        );
        assert_eq!(int(get(&sdk, &format!("{base}.pixels.red"))), 0, "{name}");
    }
    for (name, w, h) in [("0x0", 0, 0), ("0x2", 0, 2), ("2x0", 2, 0)] {
        let base = format!("cg_created_cases.{name}");
        assert_eq!(int(get(&sdk, &format!("{base}.group.w"))), w, "{name}");
        assert_eq!(int(get(&sdk, &format!("{base}.group.h"))), h, "{name}");
        assert_eq!(get(&sdk, &format!("{base}.child.exists")), "true", "{name}");
    }
    assert_eq!(get(&sdk, "cg_created_cases.no_sx_sy.group.exists"), "false");
    assert_eq!(get(&sdk, "cg_created_cases.no_sx_sy.child.exists"), "false");
    assert_eq!(int(get(&sdk, "cg_created_cases.2x2.pixels.green")), 12);
    assert_eq!(int(get(&sdk, "cg_created_cases.2x2.pixels.red")), 4);
    assert_eq!(
        get(&sdk, "cg_created_cases.2x2_empty.child.exists"),
        "false"
    );
    assert_eq!(
        int(get(&sdk, "cg_created_cases.2x2_empty.pixels.transparent")),
        4
    );
    assert_eq!(
        int(get(&sdk, "cg_created_cases.created_cginfo.sx.value")),
        0
    );
    assert_eq!(
        int(get(&sdk, "cg_created_cases.created_cginfo.sy.value")),
        0
    );

    let params = |pairs: &[(&str, EngineValue)]| -> Vec<(std::rc::Rc<str>, EngineValue, bool)> {
        pairs
            .iter()
            .map(|(name, value)| (std::rc::Rc::from(*name), value.clone(), false))
            .collect()
    };
    let iv = EngineValue::Int;
    let empty = || params(&[("FILE", EngineValue::Str(Vec::new()))]);
    for extra in [
        vec![],
        vec![("Z", iv(1))],
        vec![("SX", iv(2)), ("SY", iv(2))],
        vec![("Z", iv(1)), ("SX", iv(2))],
        vec![("Z", iv(1)), ("SY", iv(2))],
    ] {
        let mut st = state();
        st.apply_cg_resolved(b"G/", None, &params(&extra));
        assert!(
            !st.nodes
                .contains_key(&path::normalize(b"G/", None, true).path),
            "{extra:?}: no group without Z, SX and SY"
        );
    }
    let mut st = state();
    st.apply_cg_resolved(
        b"G/",
        None,
        &params(&[("Z", iv(1)), ("SX", iv(0)), ("SY", iv(0))]),
    );
    let g = path::normalize(b"G/", None, true).path;
    assert!(st.nodes.contains_key(&g), "Z, SX and SY create the set");
    assert_eq!(st.query_layer_size(&st.nodes[&g].layer, true).unwrap(), 0);
    st.apply_cg_resolved(
        b"G/A",
        None,
        &[
            (
                std::rc::Rc::from("FILE"),
                EngineValue::Str(Vec::new()),
                false,
            ),
            (std::rc::Rc::from("Z"), iv(1), false),
            (std::rc::Rc::from("E"), iv(1), false),
            (std::rc::Rc::from("A"), iv(256), false),
        ],
    );
    let a = path::normalize(b"G/A", None, false).path;
    assert!(
        st.nodes.contains_key(&a),
        "a child of an unsized set exists"
    );
    let frame = st.frame();
    assert!(
        !screen_layer_ids(&frame).contains(&a.display()),
        "neither the unsized set nor its child is drawn"
    );
    assert!(st.diagnostics().iter().all(|d| d.severity != "Recoverable"));
    for (label, file) in [
        ("file_empty", vec![("FILE", EngineValue::Str(Vec::new()))]),
        (
            "file_image",
            vec![("FILE", EngineValue::Str(b"red".to_vec()))],
        ),
        ("rid", vec![("RID", iv(1))]),
    ] {
        let mut extra = vec![("Z", iv(1)), ("SX", iv(2)), ("SY", iv(2))];
        extra.extend(file);
        let mut st = state();
        st.apply_cg_resolved(b"G/", None, &params(&extra));
        assert!(!st.nodes.contains_key(&g), "{label}: rejected on a group");
        assert!(st
            .diagnostics()
            .iter()
            .any(|d| d.code == error::code::LAYER_KIND));
    }
    let mut st = state();
    st.apply_cg_resolved(b"G/A", None, &empty());
    assert!(!st.nodes.contains_key(&a), "missing parent set rejects CG");
    assert!(st
        .diagnostics()
        .iter()
        .any(|d| d.code == error::code::LAYER_MISSING && d.detail.contains("0x18786")));
    let mut st = state();
    st.apply_cg_resolved(
        b"G",
        None,
        &params(&[("FILE", EngineValue::Str(Vec::new())), ("Z", iv(1))]),
    );
    st.apply_cg_resolved(b"G/A", None, &empty());
    assert!(!st.nodes.contains_key(&a), "image parent rejects child CG");
    let mut st = state();
    st.create_image(
        &path::normalize(b"A", None, false).path,
        TextureRef::SolidBlack1x1,
        None,
    );
    let source = path::normalize(b"A", None, false).path;
    let dest = path::normalize(b"G/A", None, false).path;
    st.cgact_copy(CopyKind::Copy2, &source, &dest, None, None, None, None);
    assert!(
        !st.nodes.contains_key(&dest),
        "CGACT does not create an implicit parent set"
    );
    assert!(st
        .diagnostics()
        .iter()
        .any(|d| d.code == error::code::LAYER_MISSING && d.detail.contains("0x18786")));

    let scene = |sized: bool| {
        let mut state = state();
        let g = LayerId::new(b":/W0/G".to_vec());
        state.create_group(&g);
        if sized {
            state.apply_cg_resolved(
                b"G/",
                None,
                &[
                    (std::rc::Rc::from("SX"), EngineValue::Int(2), false),
                    (std::rc::Rc::from("SY"), EngineValue::Int(2), false),
                ],
            );
        }
        let a = add(&mut state, "G/A", 256, 1);
        add(&mut state, "BG", 256, 0);
        (state, g, a)
    };
    let (state, g, a) = scene(false);
    assert_eq!(
        state
            .query_layer_size(&state.nodes[&g].layer, true)
            .unwrap(),
        0,
        "CGINFO[SX] of an unsized set is 0"
    );
    let frame = state.frame();
    let screen = frame
        .passes
        .iter()
        .find(|p| p.target == PassTarget::Screen)
        .expect("the screen pass");
    assert!(
        !screen
            .ops
            .iter()
            .any(|op| matches!(op, Op::Group(draw) if draw.offscreen == g)),
        "an unsized set is not drawn"
    );
    assert!(
        !screen_layer_ids(&frame).contains(&a.display()),
        "its children do not reach the screen"
    );
    assert!(
        !frame
            .passes
            .iter()
            .any(|p| p.target == PassTarget::Offscreen(g.clone())),
        "an unsized set gets no offscreen pass"
    );
    let (state, g, a) = scene(true);
    assert_eq!(
        state
            .query_layer_size(&state.nodes[&g].layer, false)
            .unwrap(),
        2
    );
    let frame = state.frame();
    let offscreen = frame
        .passes
        .iter()
        .find(|p| p.target == PassTarget::Offscreen(g.clone()))
        .expect("a sized set composes its children into its canvas");
    assert!(offscreen
        .ops
        .iter()
        .any(|op| matches!(op, Op::Layer(l) if l.id == a)));
    let screen = frame
        .passes
        .iter()
        .find(|p| p.target == PassTarget::Screen)
        .expect("the screen pass");
    assert!(screen
        .ops
        .iter()
        .any(|op| matches!(op, Op::Group(draw) if draw.offscreen == g)));
}
#[test]
fn zz_probe_es53back_z() {
    use yu_model::event::{ArgValue, Domain, VmEvent};
    let cg_args: Vec<&str> = "ID E A X Y Z SX SY TSX TSY MIPMAP TEX DXBUF DXDRAW FX FY FBX FBY FRX FRY FRZ FCX FCY FSD FMD FQU FID F REMALLOC FILE RID MID MFILE T TID TA MODE CASH LINT LINT2".split(' ').collect();
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::yscm::Command {
                name: "CG".into(),
                argc: cg_args.len() as u8,
                args: cg_args
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(*n == "ID" || *n == "FILE"),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let mut state = GfxState::new(table, GfxConfig::new(Viewport::new(1024, 768)));
    state.consume_events(&[VmEvent::DomainCall {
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
    }]);
    let before = state
        .layer(&LayerId::new(b":/W0/ES.53BACK".to_vec()))
        .unwrap()
        .z;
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
    state.consume_events(&[VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CG".into(),
        args,
        script: Some(9),
        pc: Some(100),
    }]);
    let layer = state
        .layer(&LayerId::new(b":/W0/ES.53BACK".to_vec()))
        .expect("layer");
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
    assert_eq!(children.as_ref(), &[&shown]);
    assert!(std::rc::Rc::ptr_eq(
        &order,
        &state.child_order(&state.nodes[&parent])
    ));
    state.set_layer_asset(
        &hidden,
        b"test".to_vec(),
        SizeU32 {
            width: 8,
            height: 8,
        },
    );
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

    Arc::make_mut(&mut state.nodes.get_mut(&b).expect("layer").layer).z = 10;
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
        let names = |pairs: &[(String, i64)]| -> Vec<String> {
            pairs
                .iter()
                .map(|(name, _)| format!(":/W0/{name}"))
                .collect()
        };
        let mut state = state();
        for (name, z) in order("ascending_order") {
            add(&mut state, &name, 256, z);
        }
        let drawn: Vec<String> = get(&evidence, &format!("{base}.ascending_drawn"))
            .split('"')
            .filter(|cell| {
                !cell.trim().is_empty()
                    && !cell.contains(',')
                    && !cell.contains('[')
                    && !cell.contains(']')
            })
            .map(|name| format!(":/W0/{name}"))
            .collect();
        assert_eq!(
            screen_layer_ids(&state.frame()),
            drawn,
            "siblings ascend in Z"
        );
        let mut state = super::alpha_zero_leaf_tests::state();
        for (name, z) in order("before_reinsert") {
            add(&mut state, &name, 256, z);
        }
        assert_eq!(
            screen_layer_ids(&state.frame()),
            names(&order("before_reinsert"))
        );
        state.apply_cg_resolved(
            b"A",
            None,
            &[(std::rc::Rc::from("Z"), EngineValue::Int(20), false)],
        );
        assert_eq!(
            screen_layer_ids(&state.frame()),
            names(&order("after_z_change_to_20")),
            "moving A into Z=20 places it at the tail, matching 0x429ecc -> 0x457c44"
        );
        state.apply_cg_resolved(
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
        state.apply_cg_resolved(
            b"B",
            None,
            &[(std::rc::Rc::from("Z"), EngineValue::Int(20), false)],
        );
        let after = state.frame();
        assert!(
            before.same_output(&after),
            "re-assigning the tail layer to its own Z leaves frame output unchanged"
        );
        let mut extreme = super::alpha_zero_leaf_tests::state();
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
            Some(SizeU32 {
                width: 4,
                height: 4,
            })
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
    let params = [
        "ID", "ONMOUSE", "ONMOUSE2", "ONMOUSE3", "COLOR", "SET", "SET2",
    ];
    let cmd = yu_format::yscm::Command {
        name: "CGINFO".into(),
        argc: params.len() as u8,
        args: params
            .into_iter()
            .map(|n| yu_format::yscm::Arg {
                name: n.into(),
                flag: u8::from(n == "ID"),
                kind: 0,
            })
            .collect(),
    };
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![cmd],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(100, 100)));
    state.apply_cg_resolved(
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
    state.apply_cg_resolved(
        b"G/L",
        None,
        &[
            (
                std::rc::Rc::from("FILE"),
                EngineValue::Str(b"img".to_vec()),
                false,
            ),
            (std::rc::Rc::from("X"), EngineValue::Int(5), false),
            (std::rc::Rc::from("Y"), EngineValue::Int(6), false),
            (std::rc::Rc::from("Z"), EngineValue::Int(10), false),
        ],
    );
    let q = |state: &GfxState, flag: &str, x: i64, y: i64| {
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
        state
            .query_info_with("CGINFO", &args, Some(&mut FixedSampler))
            .unwrap()
    };
    use yu_test_support::evidence::{get, int};
    let evidence = evidence!("p0_cginfo_vectors.flat.tsv");
    let expect = |name: &str| int(get(&evidence, &format!("onmouse.{name}.val")));
    assert_eq!(
        q(&state, "ONMOUSE", 15, 26),
        Value::Int(expect("onmouse_cursor_15_26_transp"))
    );
    assert_eq!(
        q(&state, "ONMOUSE2", 15, 26),
        Value::Int(expect("onmouse2_cursor_15_26_transp"))
    );
    assert_eq!(
        q(&state, "ONMOUSE3", 15, 26),
        Value::Int(expect("onmouse3_cursor_15_26_transp"))
    );
    assert_eq!(
        q(&state, "ONMOUSE", 16, 27),
        Value::Int(expect("onmouse_override_16_27_semi"))
    );
    assert_eq!(
        q(&state, "ONMOUSE2", 16, 27),
        Value::Int(expect("onmouse2_override_16_27_semi"))
    );
    assert_eq!(
        q(&state, "ONMOUSE3", 16, 27),
        Value::Int(expect("onmouse3_override_16_27_semi"))
    );
    assert_eq!(
        q(&state, "ONMOUSE", 17, 28),
        Value::Int(expect("onmouse_override_17_28_opaque"))
    );
    assert_eq!(
        q(&state, "ONMOUSE2", 17, 28),
        Value::Int(expect("onmouse2_override_17_28_opaque"))
    );
    assert_eq!(
        q(&state, "ONMOUSE3", 17, 28),
        Value::Int(expect("onmouse3_override_17_28_opaque"))
    );
    assert_eq!(
        q(&state, "ONMOUSE", 14, 26),
        Value::Int(expect("onmouse_outside_layer_14_26"))
    );
    assert_eq!(
        q(&state, "ONMOUSE2", 19, 26),
        Value::Int(expect("onmouse2_outside_layer_19_26"))
    );
    assert_eq!(
        q(&state, "ONMOUSE", 100, 26),
        Value::Int(expect("onmouse_outside_window_100_26"))
    );
    assert_eq!(
        q(&state, "ONMOUSE", -1, 26),
        Value::Int(expect("onmouse_neg_window_-1_26"))
    );
    assert_eq!(q(&state, "COLOR", 1, 1), Value::Int(0x665544));
    fn layer_of(state: &mut GfxState) -> &mut Layer {
        Arc::make_mut(
            &mut state
                .nodes
                .get_mut(&path::normalize(b"G/L", None, false).path)
                .expect("layer")
                .layer,
        )
    }
    layer_of(&mut state).visible = false;
    assert_eq!(
        q(&state, "ONMOUSE2", 17, 28),
        Value::Int(int(get(&evidence, "onmouse.onmouse2_when_E0")))
    );
    layer_of(&mut state).visible = true;
    layer_of(&mut state).alpha = 0;
    assert_eq!(
        q(&state, "ONMOUSE2", 17, 28),
        Value::Int(int(get(&evidence, "onmouse.onmouse2_when_A0")))
    );
}

#[test]
fn lint_and_lint2_queries_match_numbered_and_scalar_writes() {
    fn configured() -> (GfxState, ParamTable) {
        let params = ["ID", "LINT", "LINT2"];
        let cmd = yu_format::yscm::Command {
            name: "CGINFO".into(),
            argc: params.len() as u8,
            args: params
                .into_iter()
                .map(|n| yu_format::yscm::Arg {
                    name: n.into(),
                    flag: u8::from(n == "ID"),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![cmd],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let mut state = GfxState::new(
            table.clone(),
            GfxConfig::new(Viewport::new(100, 100)).with_button_number_info(true),
        );
        state.cg_names = vec![
            Some(std::rc::Rc::from("LINT")),
            Some(std::rc::Rc::from("LINT2")),
        ];
        state.apply_cg_resolved(
            b"BTN_A1",
            None,
            &[
                (
                    std::rc::Rc::from("FILE"),
                    EngineValue::Str(b"img".to_vec()),
                    false,
                ),
                (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
            ],
        );
        (state, table)
    }

    fn query(state: &GfxState, table: &ParamTable, id: &[u8], field: &str) -> Value {
        let slot = |name: &str| {
            table
                .params("CGINFO")
                .unwrap()
                .iter()
                .position(|p| p.name == name)
                .unwrap() as u8
        };
        state
            .query_info(
                "CGINFO",
                &[
                    ArgValue::new(slot("ID"), Value::Str(id.to_vec())),
                    ArgValue::new(slot(field), Value::Int(1)),
                ],
            )
            .unwrap()
    }

    let (mut scalar, table) = configured();
    scalar.apply_cg_parts(
        b"BTN_A1",
        None,
        &[
            ArgValue::new(0, Value::Int(11)),
            ArgValue::new(1, Value::Int(22)),
        ],
        5,
        Some(1),
        Some(2),
    );
    assert_eq!(query(&scalar, &table, b"BTN_A1", "LINT"), Value::Int(11));
    assert_eq!(query(&scalar, &table, b"BTN_A1", "LINT2"), Value::Int(22));
    assert_eq!(query(&scalar, &table, b"MISSING", "LINT"), Value::Int(0));
    assert_eq!(query(&scalar, &table, b"MISSING", "LINT2"), Value::Int(0));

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
    assert_eq!(query(&batch, &table, b"BTN_A1", "LINT"), Value::Int(1));
    assert_eq!(query(&batch, &table, b"BTN_A1", "LINT2"), Value::Int(1));
    assert_eq!(query(&batch, &table, b"MISSING", "LINT"), Value::Int(0));
    assert_eq!(query(&batch, &table, b"MISSING", "LINT2"), Value::Int(0));
}

#[test]
fn numbered_cg_matches_individual_writes_including_aliases_and_missing_layers() {
    let mut batch = state();
    let mut scalar = state();
    for s in [&mut batch, &mut scalar] {
        s.cg_names = vec![Some(std::rc::Rc::from("LINT2"))];
        add(s, "BTN_A1", 256, 0);
        add(s, "BTN_B1", 256, 1);
    }
    let a = LayerId::new(b":/W0/BTN_A1");
    let held = Arc::clone(&batch.nodes[&a].layer);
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
    assert_eq!(actual.nodes.len(), scalar.nodes.len());
    for (id, expected) in &scalar.nodes {
        assert_eq!(actual.nodes[id].layer, expected.layer);
    }
    assert_eq!(
        actual.nodes[&a].layer.extra.get("LINT2"),
        Some(&EngineValue::Int(4))
    );
    assert!(!held.extra.contains_key("LINT2"));
}

#[test]
fn button_number_rewrites_preserve_held_layers_and_skip_identical_values() {
    let mut state = state();
    state.cg_names = vec![
        Some(std::rc::Rc::from("LINT2")),
        Some(std::rc::Rc::from("LINT")),
    ];
    let id = add(&mut state, "BUTTON", 256, 0);
    for (slot, name) in [(0, "LINT2"), (1, "LINT")] {
        let set = |value| ArgValue::new(slot, Value::Int(value));
        state.apply_cg_parts(b"BUTTON", None, &[set(17)], 1, None, None);
        let snapshot = Arc::clone(&state.nodes[&id].layer);
        state.apply_cg_parts(b"BUTTON", None, &[set(17)], 2, None, None);
        assert!(Arc::ptr_eq(&snapshot, &state.nodes[&id].layer));
        state.apply_cg_parts(b"BUTTON", None, &[set(18)], 3, None, None);
        assert_eq!(snapshot.extra.get(name), Some(&EngineValue::Int(17)));
        assert_eq!(
            state.nodes[&id].layer.extra.get(name),
            Some(&EngineValue::Int(18))
        );
    }
}

#[test]
fn cg_fast_path_skips_layer_clone_on_noop_and_applies_mutations() {
    let mut state = state();
    state.cg_names = vec![
        Some(std::rc::Rc::from("ID")),
        Some(std::rc::Rc::from("A")),
        Some(std::rc::Rc::from("Z")),
        Some(std::rc::Rc::from("X")),
    ];
    let a = add(&mut state, "A", 0, 0);
    let b = add(&mut state, "B", 256, 1);
    state.apply_cg_parts(
        b"A",
        None,
        &[ArgValue::new(1, Value::Int(0))],
        1,
        None,
        None,
    );
    let held = Arc::clone(&state.nodes.get(&a).expect("A").layer);
    state.apply_cg_parts(
        b"A",
        None,
        &[ArgValue::new(1, Value::Int(0))],
        1,
        None,
        None,
    );
    assert!(Arc::ptr_eq(&held, &state.nodes.get(&a).expect("A").layer));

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
    let updated = &state.nodes.get(&a).expect("A").layer;
    assert_eq!(updated.alpha, 0);
    assert_eq!(updated.pending_alpha, 256);
    assert_eq!(updated.z, 10);
    assert_eq!(updated.transform.x, 12.0);
    assert_eq!(screen_layer_ids(&state.frame()), vec![b.display()]);
    state.on_event(&VmEvent::FrameEnd { frame: 2 });
    assert_eq!(state.nodes.get(&a).expect("A").layer.alpha, 256);
    assert_eq!(
        screen_layer_ids(&state.frame()),
        vec![b.display(), a.display()]
    );
}

#[test]
fn window_and_windowinfo_match_0474_unicorn_vectors() {
    use yu_test_support::evidence::{get, int, ints};
    let evidence = evidence!("p0_window_vectors.flat.tsv");
    let text = |path: &str| get(&evidence, path).trim_matches('"').to_string();
    let hex_bytes = |path: &str| -> Vec<u8> {
        let hex = text(path);
        assert!(hex.len() % 2 == 0, "{path}");
        (0..hex.len())
            .step_by(2)
            .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("hex byte"))
            .collect()
    };
    let win_params = [
        "NO",
        "CAPTION",
        "A",
        "E",
        "X",
        "Y",
        "Z",
        "SX",
        "SY",
        "WSX",
        "WSY",
        "ACTIVE",
        "FULLSCREENBUTTON",
        "FULLSCREEN",
        "MINIMIZE",
        "MAXIMIZE",
        "MAXMODE",
        "MINMODE",
        "CLOSEMODE",
        "FLASH",
        "FLASHTIME",
        "CGID",
    ];
    let info_params = [
        "NO",
        "LET",
        "EXIST",
        "A",
        "E",
        "ACTIVE",
        "CAPTION",
        "X",
        "Y",
        "Z",
        "SX",
        "SY",
        "WSX",
        "WSY",
        "DISPLAYNO",
        "FULLSCREEN",
        "FULLSCREEN2",
        "MINIMIZE",
        "MAXMODE",
        "MINMODE",
        "CLOSEMODE",
    ];
    let mk = |name: &str, args: &[&str]| yu_format::yscm::Command {
        name: name.into(),
        argc: args.len() as u8,
        args: args
            .iter()
            .map(|a| yu_format::yscm::Arg {
                name: (*a).into(),
                flag: 0,
                kind: 0,
            })
            .collect(),
    };
    let table = yu_format::yscm::CommandTable {
        version: 474,
        commands: vec![mk("WINDOW", &win_params), mk("WINDOWINFO", &info_params)],
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    let init_caption = hex_bytes("window_caption_ae_flash.init_caption_hex");
    let mut cfg = GfxConfig::new(Viewport::new(1024, 768));
    cfg.window_title = init_caption.clone();
    let mut state = GfxState::new(params, cfg);

    let wslot = |name: &str| win_params.iter().position(|p| *p == name).unwrap() as u8;
    let islot = |name: &str| info_params.iter().position(|p| *p == name).unwrap() as u8;
    let q = |st: &GfxState, no: i64, field: &str| {
        st.query_info(
            "WINDOWINFO",
            &[
                ArgValue::new(islot("NO"), Value::Int(no)),
                ArgValue::new(islot(field), Value::Int(1)),
            ],
        )
        .unwrap()
    };

    assert_eq!(q(&state, 0, "CAPTION"), Value::Str(init_caption));
    assert_eq!(q(&state, 0, "A"), Value::Int(256));
    assert_eq!(q(&state, 0, "E"), Value::Int(1));

    let updated_caption = hex_bytes("window_caption_ae_flash.updated_caption_hex");
    let (a0, e0) = (
        int(get(&evidence, "window_caption_ae_flash.a0_keeps_e1.A")),
        int(get(&evidence, "window_caption_ae_flash.a0_keeps_e1.E")),
    );
    state.apply_window(&[
        ArgValue::new(wslot("CAPTION"), Value::Str(updated_caption.clone())),
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("A"), Value::Int(a0)),
        ArgValue::new(wslot("FLASH"), Value::Int(5)),
        ArgValue::new(wslot("FLASHTIME"), Value::Int(250)),
    ]);
    assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());
    assert_eq!(q(&state, 0, "CAPTION"), Value::Str(updated_caption));
    assert_eq!(q(&state, 0, "A"), Value::Int(a0));
    assert_eq!(q(&state, 0, "E"), Value::Int(e0));

    let fallback = text("window_caption_ae_flash.empty_caption_fallback");
    state.apply_window(&[
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("CAPTION"), Value::Str(Vec::new())),
    ]);
    assert_eq!(q(&state, 0, "CAPTION"), Value::Str(fallback.into_bytes()));

    let after_sx = ints(get(
        &evidence,
        "window_sizing_and_constraints.after_sx_1280",
    ));
    state.apply_window(&[
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("SX"), Value::Int(after_sx[0])),
    ]);
    assert_eq!(q(&state, 0, "SX"), Value::Int(after_sx[0]));
    assert_eq!(q(&state, 0, "SY"), Value::Int(after_sx[1]));

    let after_sy = ints(get(&evidence, "window_sizing_and_constraints.after_sy_720"));
    state.apply_window(&[
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("SY"), Value::Int(after_sy[1])),
    ]);
    assert_eq!(q(&state, 0, "SX"), Value::Int(after_sy[0]));
    assert_eq!(q(&state, 0, "SY"), Value::Int(after_sy[1]));

    let wsx = ints(get(
        &evidence,
        "window_sizing_and_constraints.wsx_640_client_rect",
    ));
    state.apply_window(&[
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("WSX"), Value::Int(wsx[0])),
    ]);
    assert_eq!(q(&state, 0, "WSX"), Value::Int(wsx[0]));
    assert_eq!(q(&state, 0, "WSY"), Value::Int(wsx[1]));

    let wsy = ints(get(
        &evidence,
        "window_sizing_and_constraints.wsy_540_client_rect",
    ));
    state.apply_window(&[
        ArgValue::new(wslot("NO"), Value::Int(0)),
        ArgValue::new(wslot("WSY"), Value::Int(wsy[1])),
    ]);
    assert_eq!(q(&state, 0, "WSX"), Value::Int(wsy[0]));
    assert_eq!(q(&state, 0, "WSY"), Value::Int(wsy[1]));

    let missing = "secondary_window_and_missing_queries.missing_win3";
    assert_eq!(
        q(&state, 3, "EXIST"),
        Value::Int(int(get(&evidence, &format!("{missing}.EXIST"))))
    );
    assert_eq!(
        q(&state, 3, "SX"),
        Value::Int(int(get(&evidence, &format!("{missing}.SX_int"))))
    );
    assert_eq!(
        q(&state, 3, "CAPTION"),
        Value::Str(text(&format!("{missing}.CAPTION_str")).into_bytes())
    );

    let defaults = "secondary_window_and_missing_queries.new_win1_defaults";
    let field = |name: &str| int(get(&evidence, &format!("{defaults}.{name}")));
    let sub_caption = text(&format!("{defaults}.CAPTION"));
    state.apply_window(&[
        ArgValue::new(
            wslot("CAPTION"),
            Value::Str(sub_caption.clone().into_bytes()),
        ),
        ArgValue::new(wslot("NO"), Value::Int(1)),
    ]);
    assert_eq!(q(&state, 1, "EXIST"), Value::Int(field("EXIST")));
    assert_eq!(q(&state, 1, "SX"), Value::Int(field("SX")));
    assert_eq!(q(&state, 1, "SY"), Value::Int(field("SY")));
    assert_eq!(q(&state, 1, "A"), Value::Int(field("A")));
    assert_eq!(q(&state, 1, "E"), Value::Int(field("E")));
    assert_eq!(
        q(&state, 1, "CAPTION"),
        Value::Str(sub_caption.into_bytes())
    );
    assert_eq!(q(&state, 1, "CLOSEMODE"), Value::Int(field("CLOSEMODE")));
    assert_eq!(q(&state, 1, "MAXMODE"), Value::Int(field("MAXMODE")));
    assert_eq!(q(&state, 1, "MINMODE"), Value::Int(field("MINMODE")));
    assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());
}

#[test]
fn window_and_windowinfo_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("p0_window_vectors.flat.tsv");
    let game = evidence!("p0_window_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("p0_window_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "5");
    assert_eq!(
        get(&sdk, "window_chrome_modes.minimize.show_calls.0.cmd"),
        "6"
    );
    assert_eq!(
        get(&sdk, "window_chrome_modes.minimize.show_calls.1.cmd"),
        "0"
    );
    assert_eq!(get(&sdk, "window_chrome_modes.maximize.show_calls"), "[]");
    assert_eq!(get(&sdk, "window_chrome_modes.modes.maxmode"), "3");
    assert_eq!(get(&sdk, "window_chrome_modes.modes.minmode"), "2");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.window"), get(&check, "handlers.87.game"));
    assert_eq!(
        get(&diff, "twins.windowinfo"),
        get(&check, "handlers.89.game")
    );
}

#[test]
fn float_typed_integer_keywords_truncate_toward_zero() {
    use yu_test_support::evidence::{get, int};
    let evidence = evidence!("p0_arg_range_vectors.flat.tsv");
    let cg_params = ["ID", "E", "A", "X", "Y", "Z", "SX", "SY", "MODE", "FILE"];
    let table = yu_format::yscm::CommandTable {
        version: 474,
        commands: vec![yu_format::yscm::Command {
            name: "CG".into(),
            argc: cg_params.len() as u8,
            args: cg_params
                .iter()
                .map(|a| yu_format::yscm::Arg {
                    name: (*a).into(),
                    flag: 0,
                    kind: 0,
                })
                .collect(),
        }],
        messages: Vec::new(),
        key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
    };
    let params = ParamTable::new(YscmTable::from_format(table).unwrap());
    let cases: [(&str, &str, f64); 11] = [
        ("X=28.7", "X", 28.7),
        ("X=-28.7", "X", -28.7),
        ("X=0.999", "X", 0.999),
        ("X=-0.999", "X", -0.999),
        ("X=2500000000.0", "X", 2.5e9),
        ("X=-2500000000.0", "X", -2.5e9),
        ("Y=7.5", "Y", 7.5),
        ("A=100.6", "A", 100.6),
        ("A=256.9", "A", 256.9),
        ("A=256.0", "A", 256.0),
        ("Z=10.5", "Z", 10.5),
    ];
    let mut fast = GfxState::new(params.clone(), GfxConfig::new(Viewport::new(1024, 768)));
    let id = add(&mut fast, "A", 256, 0);
    let mut slow = GfxState::new(params.clone(), GfxConfig::new(Viewport::new(1024, 768)));
    let slow_id = add(&mut slow, "A", 256, 0);
    for (label, kw, value) in cases {
        let base = format!("cg.float_args.{label}");
        assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0, "{label}");
        assert_eq!(
            get(&evidence, &format!("{base}.errors")).trim(),
            "[]",
            "{label}"
        );
        let slot = |n: &str| {
            params
                .params("CG")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        fast.apply_cg_parts(
            b"A",
            None,
            &[ArgValue::new(slot(kw), Value::Float(value))],
            1,
            None,
            None,
        );
        slow.apply_cg_resolved(
            b"A",
            None,
            &[(std::rc::Rc::from(kw), EngineValue::Float(value), false)],
        );
        for (name, state, id) in [("fast", &fast, &id), ("general", &slow, &slow_id)] {
            let layer = &state.nodes[id].layer;
            let low_dword = |v: f64| (v as i64) as i32 as i64;
            assert_eq!(
                low_dword(layer.transform.x),
                int(get(&evidence, &format!("{base}.x"))),
                "{label} ({name} path) x"
            );
            assert_eq!(
                low_dword(layer.transform.y),
                int(get(&evidence, &format!("{base}.y"))),
                "{label} ({name} path) y"
            );
            assert_eq!(
                i64::from(layer.pending_alpha),
                int(get(&evidence, &format!("{base}.pendA"))),
                "{label} ({name} path) pending alpha"
            );
            assert!(
                state.diagnostics().is_empty(),
                "{label} ({name}): {:?}",
                state.diagnostics()
            );
        }
    }
}

#[test]
fn composite_masked_transition_matches_compositor_evidence() {
    use yu_test_support::evidence::{get, int, nested_u8};
    let evidence = evidence!("render_compositor_vectors_game.flat.tsv");
    let mask_from_evidence = |base: &str| -> Vec<u8> {
        nested_u8(get(&evidence, &format!("{base}.mask")))
            .chunks_exact(4)
            .flat_map(|m| [m[2], m[1], m[0], m[3]])
            .collect()
    };
    let group_path = path::normalize(b"G/", None, false).path;
    for tag in [
        "op_ta0_t256",
        "op_ta0_t0",
        "op_ta0_t128_a128",
        "op_ta1_t256",
        "op_ta128_t64",
        "op_ta128_t64_a128",
        "op_ta128_t256",
        "op_ta256_t256",
        "op_ta64_t256",
        "op_ta256_t64",
        "op_ta256_t64_a128",
        "al_ta0_t256",
        "al_ta1_t64_a128",
        "al_ta128_t256",
        "al_ta128_t64_a128",
        "al_ta256_t64_a128",
        "al_ta256_t64_sa128",
        "al_ta256_t64_sa255",
    ] {
        let base = format!("r2_mask_transition_tid_ta.{tag}");
        let mask_rgba = mask_from_evidence(&base);
        let field = |name: &str| int(get(&evidence, &format!("{base}.params.{name}")));
        let (t, ta, la, flag7e, sa) = (
            field("progress") as i16,
            field("softness") as i16,
            field("layer_a") as i16,
            field("flag7e") == 1,
            field("src_alpha") as u8,
        );
        let expected = nested_u8(get(&evidence, &format!("{base}.pixels")));
        let mut state = state();
        state.apply_cg_resolved(
            b"G/",
            None,
            &[
                (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
                (std::rc::Rc::from("SX"), EngineValue::Int(4), false),
                (std::rc::Rc::from("SY"), EngineValue::Int(1), false),
            ],
        );
        let group = group_path.clone();
        let image = |state: &mut GfxState, id: &LayerId, pixels: Vec<u8>, key: &str| {
            let texture = std::rc::Rc::new(yu_gfx::surface::Texture {
                width: 4,
                height: 1,
                rgba: pixels,
            });
            let frozen = CopyId(state.next_copy());
            let surface = yu_gfx::FrozenSurface::Asset(
                yu_gfx::FrozenAsset::from_pixels(
                    std::rc::Rc::from(key.as_bytes()),
                    std::rc::Rc::clone(&texture),
                )
                .unwrap(),
            );
            state.frozen_pixels.insert(
                frozen,
                FrozenVersion {
                    owner: id.clone(),
                    surface,
                    tinted_glyph: false,
                },
            );
            state.create_image(
                id,
                TextureRef::Snapshot(frozen),
                Some(SizeU32 {
                    width: 4,
                    height: 1,
                }),
            );
        };
        let background = path::normalize(b"G/D", None, false).path;
        image(&mut state, &background, [60, 40, 20, 255].repeat(4), "D");
        {
            let layer = Arc::make_mut(&mut state.nodes.get_mut(&background).unwrap().layer);
            layer.z = 10;
        }
        let mask = path::normalize(b"G/M", None, false).path;
        image(&mut state, &mask, mask_rgba.clone(), "M");
        {
            let layer = Arc::make_mut(&mut state.nodes.get_mut(&mask).unwrap().layer);
            layer.z = 1;
            layer.visible = false;
        }
        let source = path::normalize(b"G/S", None, false).path;
        image(&mut state, &source, [180, 200, 220, sa].repeat(4), "S");
        {
            let layer = Arc::make_mut(&mut state.nodes.get_mut(&source).unwrap().layer);
            layer.z = 20;
            layer.alpha = la;
            layer.alpha_aware = flag7e;
        }
        state.apply_cg_resolved(
            b"G/S",
            None,
            &[
                (
                    std::rc::Rc::from("T"),
                    EngineValue::Int(i64::from(t)),
                    false,
                ),
                (
                    std::rc::Rc::from("TA"),
                    EngineValue::Int(i64::from(ta)),
                    false,
                ),
                (
                    std::rc::Rc::from("TID"),
                    EngineValue::Str(b"G/M".to_vec()),
                    false,
                ),
            ],
        );
        let surface = state
            .freeze_composite(&group, CopyRegion::Full)
            .unwrap_or_else(|| panic!("{tag}: composition"));
        let mut got = Vec::new();
        for x in 0..4 {
            let px = surface.pixel(x, 0).expect("pixel");
            got.extend_from_slice(&[px[2], px[1], px[0], px[3]]);
        }
        assert_eq!(got, expected, "{tag}");
    }
}

#[test]
fn non_normal_composite_uses_cropped_asset_origin() {
    let mut state = state();
    let path = LayerId::new(b"crop");
    state.create_image(&path, TextureRef::SolidBlack1x1, None);
    let mut layer = state.layer(&path).unwrap().clone();
    layer.blend = BlendMode::Add;
    layer.alpha = 256;
    let pixels = yu_gfx::surface::Texture {
        width: 2,
        height: 2,
        rgba: vec![
            10, 20, 30, 255, 40, 50, 60, 255, 70, 80, 90, 255, 100, 110, 120, 255,
        ],
    };
    let asset = yu_gfx::FrozenAsset::from_pixels(
        std::rc::Rc::from(b"crop".as_slice()),
        std::rc::Rc::new(pixels),
    )
    .unwrap();
    let surface = yu_gfx::FrozenSurface::Asset(asset).copy_region(
        CopyRegion::Partial {
            x: Some(1),
            y: Some(0),
            x2: Some(1),
            y2: Some(1),
        },
        SizeU32 {
            width: 1,
            height: 2,
        },
    );
    let mut composite = yu_gfx::surface::composite::Composite::new(
        SizeU32 {
            width: 1,
            height: 2,
        },
        [0; 4],
    );
    composite
        .push(
            surface,
            SizeU32 {
                width: 1,
                height: 2,
            },
            0,
            0,
            &layer,
            false,
            TextureFilter::unknown(),
            None,
        )
        .unwrap();
    let output = composite
        .finish(&yu_gfx::surface::composite::PendingCache::default())
        .unwrap();
    assert_eq!(output.pixel(0, 0), Some([40, 50, 60, 255]));
    assert_eq!(output.pixel(0, 1), Some([100, 110, 120, 255]));
}

#[test]
fn copy2_freezes_the_copy_independently_of_the_source() {
    use yu_model::event::{ArgValue, Domain, VmEvent};
    use yu_test_support::evidence::{get, nested_u8};
    let evidence = evidence!("merge_copy_vectors.flat.tsv");
    let params = ["ID", "ID2", "COPY", "COPY2"];
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::yscm::Command {
                name: "CGACT".into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2")),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let v = nested_u8(get(&evidence, "copy2_freeze.copied_pixel"));
    let copied = [v[0], v[1], v[2], v[3]];
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let a = add(&mut state, "A", 256, 0);
    let b = add(&mut state, "B", 256, 1);
    for (id, fill) in [(&a, copied), (&b, [1, 2, 3, 4])] {
        let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
        l.fill = Some(fill);
        l.kind = LayerKind::Image {
            size: Some(SizeU32 {
                width: 4,
                height: 4,
            }),
        };
    }
    let slot = |n: &str| {
        table
            .params("CGACT")
            .unwrap()
            .iter()
            .position(|p| p.name == n)
            .unwrap() as u8
    };
    state.consume_events(&[VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args: vec![
            ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
            ArgValue::new(slot("ID2"), Value::Str(b"B".to_vec())),
            ArgValue::new(slot("COPY2"), Value::Int(1)),
        ],
        script: None,
        pc: None,
    }]);
    let TextureRef::Snapshot(id) = state.nodes[&b].layer.texture else {
        panic!(
            "COPY2 must leave ID2 on a frozen snapshot: {:?}",
            state.nodes[&b].layer.texture
        );
    };
    let frozen = state
        .frozen_surface(id)
        .expect("frozen copy")
        .to_texture()
        .rgba;
    assert_eq!(frozen.chunks_exact(4).count(), 16);
    assert!(frozen.chunks_exact(4).all(|p| p == copied));
    let rebind = |state: &mut GfxState, texture: TextureRef, fill: Option<[u8; 4]>| {
        let l = Arc::make_mut(&mut state.nodes.get_mut(&a).expect("A").layer);
        l.texture = texture;
        l.fill = fill;
    };
    assert_eq!(
        get(&evidence, "copy2_freeze.source_overwrite_ignored"),
        "true"
    );
    rebind(&mut state, TextureRef::SolidBlack1x1, Some([0x99; 4]));
    assert_eq!(
        state
            .frozen_surface(id)
            .expect("frozen copy")
            .to_texture()
            .rgba,
        frozen
    );
    assert_eq!(
        get(&evidence, "copy2_freeze.source_destroy_ignored"),
        "true"
    );
    rebind(&mut state, TextureRef::None, None);
    assert_eq!(
        state
            .frozen_surface(id)
            .expect("frozen copy")
            .to_texture()
            .rgba,
        frozen
    );
    assert_eq!(
        get(&evidence, "copy2_freeze.same_name_rebind_ignored"),
        "true"
    );
    rebind(&mut state, TextureRef::SolidBlack1x1, Some([0x77; 4]));
    assert_eq!(
        state
            .frozen_surface(id)
            .expect("frozen copy")
            .to_texture()
            .rgba,
        frozen
    );
    assert_eq!(get(&evidence, "copy2_freeze.site_count"), "90");
}

#[test]
fn copy2_region_boundaries_match_0474_vectors() {
    use yu_model::event::{ArgValue, Domain, VmEvent};
    use yu_test_support::evidence::{get, nested_u8};
    let evidence = evidence!("render_boundary_vectors.flat.tsv");
    let params = ["ID", "ID2", "X", "Y", "X2", "Y2", "COPY2"];
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::yscm::Command {
                name: "CGACT".into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2")),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let v = nested_u8(get(&evidence, "copy2_same_layer_region.state.pixels"));
    let corner = [v[0], v[1], v[2], v[3]];
    assert_eq!(v.len(), 16, "a 2x2 window");
    let size_of = |key: &str| -> (u32, u32) {
        (
            get(&evidence, &format!("{key}.state.w")).parse().unwrap(),
            get(&evidence, &format!("{key}.state.h")).parse().unwrap(),
        )
    };
    let copy = |args: &[(i64, i64, i64, i64)], same_layer: bool| -> GfxState {
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        for (id, fill) in [(&a, corner), (&b, [9; 4])] {
            let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
            l.fill = Some(fill);
            l.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: 4,
                    height: 4,
                }),
            };
        }
        let slot = |n: &str| {
            table
                .params("CGACT")
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let mut ev = vec![
            ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
            ArgValue::new(
                slot("ID2"),
                Value::Str(if same_layer { b"A" } else { b"B" }.to_vec()),
            ),
        ];
        for (x, y, x2, y2) in args {
            ev.push(ArgValue::new(slot("X"), Value::Int(*x)));
            ev.push(ArgValue::new(slot("Y"), Value::Int(*y)));
            ev.push(ArgValue::new(slot("X2"), Value::Int(*x2)));
            ev.push(ArgValue::new(slot("Y2"), Value::Int(*y2)));
        }
        ev.push(ArgValue::new(slot("COPY2"), Value::Int(1)));
        state.consume_events(&[VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args: ev,
            script: None,
            pc: None,
        }]);
        state
    };
    for (key, region, same_layer) in [
        ("copy2_same_layer_region", [(2, 2, 3, 3)], true),
        ("copy2_overhang_clips_to_source", [(2, 2, 9, 9)], false),
    ] {
        let state = copy(&region, same_layer);
        let target = if same_layer {
            LayerId::new(b":/W0/A".to_vec())
        } else {
            LayerId::new(b":/W0/B".to_vec())
        };
        let TextureRef::Snapshot(id) = state.nodes[&target].layer.texture else {
            panic!("{key}: COPY2 leaves a frozen snapshot");
        };
        let tex = state.frozen_surface(id).expect("frozen copy").to_texture();
        assert_eq!((tex.width, tex.height), size_of(key), "{key}");
        assert!(
            tex.rgba.chunks_exact(4).all(|p| p == corner),
            "{key}: the (2,2) corner pixel everywhere"
        );
    }
    let one = nested_u8(get(&evidence, "copy2_1x1.state.pixels"));
    let source_one = [one[0], one[1], one[2], one[3]];
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let a = add(&mut state, "A", 256, 0);
    let b = add(&mut state, "B", 256, 1);
    for (id, fill) in [(&a, source_one), (&b, [1, 2, 3, 4])] {
        let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
        l.fill = Some(fill);
        l.kind = LayerKind::Image {
            size: Some(SizeU32 {
                width: 1,
                height: 1,
            }),
        };
    }
    let slot = |n: &str| {
        table
            .params("CGACT")
            .unwrap()
            .iter()
            .position(|p| p.name == n)
            .unwrap() as u8
    };
    state.consume_events(&[VmEvent::DomainCall {
        frame: 1,
        domain: Domain::Graphics,
        name: "CGACT".into(),
        args: vec![
            ArgValue::new(slot("ID"), Value::Str(b"A".to_vec())),
            ArgValue::new(slot("ID2"), Value::Str(b"B".to_vec())),
            ArgValue::new(slot("COPY2"), Value::Int(1)),
        ],
        script: None,
        pc: None,
    }]);
    let TextureRef::Snapshot(id) = state.nodes[&b].layer.texture else {
        panic!("copy2_1x1 onto B: COPY2 leaves a frozen snapshot");
    };
    let tex = state.frozen_surface(id).expect("copy").to_texture();
    assert_eq!((tex.width, tex.height), size_of("copy2_1x1"));
    assert_eq!(tex.rgba, source_one);

    assert_eq!(get(&evidence, "copy2_reversed_degenerate.fault"), "null");
    assert_eq!(
        (
            get(&evidence, "copy2_reversed_degenerate.w")
                .parse::<u32>()
                .unwrap(),
            get(&evidence, "copy2_reversed_degenerate.h")
                .parse::<u32>()
                .unwrap(),
        ),
        (0xffff_fffe, 0xffff_fffe),
        "the engine keeps the wrapped size; the port clamps to the corner pixel"
    );
    let state = copy(&[(3, 3, 0, 0)], false);
    let TextureRef::Snapshot(id) = state.nodes[&LayerId::new(b":/W0/B".to_vec())].layer.texture
    else {
        panic!("reversed region: COPY2 leaves a frozen snapshot");
    };
    let tex = state.frozen_surface(id).expect("frozen copy").to_texture();
    assert_eq!((tex.width, tex.height), (1, 1));
    assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());
}

#[test]
fn ea_lifecycle_matches_0474_vectors() {
    use yu_model::event::{ArgValue, Domain, VmEvent};
    use yu_test_support::evidence::{get, int, nested_u8};
    for evidence in [
        evidence!("ea_lifecycle_vectors.flat.tsv"),
        evidence!("ea_lifecycle_vectors_game.flat.tsv"),
    ] {
        let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(matches!(*n, "ID" | "ID2" | "FILE")),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![
                    command("CG", &["ID", "E", "A", "FILE", "X", "Y", "Z", "SX", "SY"]),
                    command("CGACT", &["ID", "ID2", "SET", "RECTPAINT3"]),
                ],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let slot = |cmd: &str, n: &str| {
            table
                .params(cmd)
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let cgact = |state: &mut GfxState, args: &[(&str, Value)]| {
            let args: Vec<ArgValue> = args
                .iter()
                .map(|(k, v)| ArgValue::new(slot("CGACT", k), v.clone()))
                .collect();
            state.consume_events(&[VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args,
                script: None,
                pc: None,
            }]);
        };
        let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue)]| {
            state.apply_cg_resolved(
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
        let layer = &state.nodes[&a].layer;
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
        let layer = &state.nodes[&a].layer;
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
        assert_eq!(
            i64::from(layer.visible),
            int(get(&evidence, &format!("{base}.live_e")))
        );
        assert_eq!(
            i64::from(layer.alpha),
            int(get(&evidence, &format!("{base}.live_a")))
        );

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
        for (key, early) in [
            ("frame_flush_preorder", false),
            ("group_cgact_early_flush", true),
        ] {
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
                    &[
                        ("ID", Value::Str(b"A/".to_vec())),
                        ("RECTPAINT3", Value::Int(1)),
                    ],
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
                let layer = &state.nodes[&layer_path].layer;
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
        assert_eq!(
            get(&evidence, "frame_flush_preorder.pending_flags_cleared"),
            "true"
        );

        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        cg(&mut state, b"A", &[("E", intv(0)), ("A", intv(128))]);
        cg(
            &mut state,
            b"A",
            &[("FILE", EngineValue::Str(b"x".to_vec()))],
        );
        let layer = &state.nodes[&a].layer;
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

#[test]
fn screen_copy_reads_the_command_time_composition_after_the_flush() {
    use yu_model::event::{ArgValue, Domain, VmEvent};
    use yu_test_support::evidence::{get, int, ints};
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
        assert_eq!(
            get(&diff, &format!("twins.{twin}")),
            get(&check, key),
            "{twin}"
        );
    }
    assert_eq!(get(&diff, "twins.copy2"), get(&normalized, "0x42bc48.game"));
    for case in ["hide_fg", "repaint_fg"] {
        let base = format!("{case}.");
        assert_eq!(
            get(&sdk, &format!("{base}key_steps")),
            r#"["classify","lookup","flush","compose(in_dl=1)","classify","lookup","copy2"]"#,
            "{case}"
        );
        assert_eq!(
            get(&sdk, &format!("{base}frame_end_steps")),
            r#"["compose(in_dl=0)"]"#
        );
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
        assert_eq!(
            get(&sdk, &format!("{base}copy")),
            get(&sdk, &format!("{base}copy2"))
        );
        assert_eq!(
            get(&sdk, &format!("{base}jobs_during_cgact.0.parent")),
            "\":/W0\""
        );
    }
    assert_eq!(ints(get(&sdk, "hide_fg.c1")), [128, 0, 128, 255]);
    assert_eq!(ints(get(&sdk, "hide_fg.copy")), [0, 0, 255, 255]);
    assert_eq!(int(get(&sdk, "hide_fg.fg_live_e")), 0);
    assert_eq!(ints(get(&sdk, "repaint_fg.copy")), [0, 128, 128, 255]);

    let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
        name: name.into(),
        argc: params.len() as u8,
        args: params
            .iter()
            .map(|n| yu_format::yscm::Arg {
                name: (*n).into(),
                flag: u8::from(matches!(*n, "ID" | "ID2")),
                kind: 0,
            })
            .collect(),
    };
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![
                command("CG", &["ID", "E", "A", "Z"]),
                command("CGACT", &["ID", "ID2", "SET", "COPY2", "RECTPAINT"]),
            ],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let slot = |cmd: &str, n: &str| {
        table
            .params(cmd)
            .unwrap()
            .iter()
            .position(|p| p.name == n)
            .unwrap() as u8
    };
    let cgact = |state: &mut GfxState, args: &[(&str, Value)]| {
        let args: Vec<ArgValue> = args
            .iter()
            .map(|(k, v)| ArgValue::new(slot("CGACT", k), v.clone()))
            .collect();
        state.consume_events(&[VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args,
            script: None,
            pc: None,
        }]);
    };
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let d = add(&mut state, "D", 256, -1);
    Arc::make_mut(&mut state.nodes.get_mut(&d).unwrap().layer).visible = false;
    let bg = add(&mut state, "BG", 256, 0);
    let fg = add(&mut state, "FG", 128, 1);
    state.apply_cg_resolved(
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
    assert!(
        matches!(op.source, CopySource::Screen(_)),
        "{:?}",
        op.source
    );
    assert_eq!(op.dest, d);
    let snapshot = state
        .screen_snapshots
        .get(&op.id)
        .expect("the screen snapshot taken at the command");
    let drawn: Vec<LayerId> = snapshot
        .replay_layers()
        .iter()
        .map(|l| l.id.clone())
        .collect();
    assert!(drawn.contains(&bg), "{drawn:?}");
    assert!(
        !drawn.contains(&fg),
        "the snapshot is composed after the flush: {drawn:?}"
    );
}

#[test]
fn ea_sequence_matches_0474_vectors() {
    use yu_test_support::evidence::{get, int, nested_u8};
    for evidence in [
        evidence!("ea_sequence_vectors.flat.tsv"),
        evidence!("ea_sequence_vectors_game.flat.tsv"),
    ] {
        let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
            name: name.into(),
            argc: params.len() as u8,
            args: params
                .iter()
                .map(|n| yu_format::yscm::Arg {
                    name: (*n).into(),
                    flag: u8::from(matches!(*n, "ID" | "ID2" | "FILE")),
                    kind: 0,
                })
                .collect(),
        };
        let table = ParamTable::new(
            YscmTable::from_format(yu_format::yscm::CommandTable {
                version: 474,
                commands: vec![
                    command("CG", &["ID", "E", "A", "FILE", "Z", "X", "Y"]),
                    command("CGACT", &["ID", "ID2", "SET", "RECTPAINT3", "COPY"]),
                    command("CGINFO", &["ID", "E", "A"]),
                ],
                messages: Vec::new(),
                key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
            })
            .unwrap(),
        );
        let slot = |cmd: &str, n: &str| {
            table
                .params(cmd)
                .unwrap()
                .iter()
                .position(|p| p.name == n)
                .unwrap() as u8
        };
        let cgact = |state: &mut GfxState, args: &[(&str, Value)]| {
            let args: Vec<ArgValue> = args
                .iter()
                .map(|(k, v)| ArgValue::new(slot("CGACT", k), v.clone()))
                .collect();
            state.consume_events(&[VmEvent::DomainCall {
                frame: 1,
                domain: Domain::Graphics,
                name: "CGACT".into(),
                args,
                script: None,
                pc: None,
            }]);
        };
        let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue, bool)]| {
            state.apply_cg_resolved(
                id,
                None,
                &params
                    .iter()
                    .map(|(k, v, o)| (std::rc::Rc::from(*k), v.clone(), *o))
                    .collect::<Vec<_>>(),
            );
        };
        let info = |state: &GfxState, id: &[u8], field: &str| -> i64 {
            match state
                .query_info(
                    "CGINFO",
                    &[
                        ArgValue::new(slot("CGINFO", "ID"), Value::Str(id.to_vec())),
                        ArgValue::new(slot("CGINFO", field), Value::Int(1)),
                    ],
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
        cg(
            &mut state,
            b"A",
            &[("E", intv(0), false), ("A", intv(128), false)],
        );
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
            info(&state, b"A", "E"),
            int(get(&evidence, &format!("{base}.before_flush.live_e")))
        );
        assert_eq!(
            info(&state, b"A", "A"),
            int(get(&evidence, &format!("{base}.before_flush.live_a")))
        );
        {
            let layer = &state.nodes[&a].layer;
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
            info(&state, b"A", "E"),
            int(get(&evidence, &format!("{base}.after_flush.live_e")))
        );
        assert_eq!(
            info(&state, b"A", "A"),
            int(get(&evidence, &format!("{base}.after_flush.live_a")))
        );
        assert_eq!(
            get(&evidence, &format!("{base}.flush_order")).trim(),
            "[\"A\"]"
        );

        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 200, 0);
        for _ in 0..2 {
            cg(&mut state, b"A", &[("A", intv(30), true)]);
        }
        let base = "relative_alpha_uses_live";
        let layer = &state.nodes[&a].layer;
        assert_eq!(
            i64::from(layer.pending_alpha),
            int(get(
                &evidence,
                &format!("{base}.after_two_writes.pending_a")
            ))
        );
        assert_eq!(
            i64::from(layer.pending_alpha_dirty),
            int(get(
                &evidence,
                &format!("{base}.after_two_writes.pending_a_flag")
            ))
        );
        assert_eq!(
            i64::from(layer.alpha),
            int(get(&evidence, &format!("{base}.after_two_writes.live_a")))
        );
        assert_eq!(
            info(&state, b"A", "A"),
            int(get(&evidence, &format!("{base}.cginfo_before_flush")))
        );
        state.on_event(&VmEvent::FrameEnd { frame: 1 });
        assert_eq!(
            info(&state, b"A", "A"),
            int(get(&evidence, &format!("{base}.after_flush.live_a")))
        );
        assert_eq!(
            int(get(&evidence, &format!("{base}.after_flush.live_a"))),
            230
        );

        for i in 0.. {
            let base = format!("cg_alpha_operator_matrix.operators.{i}");
            if !evidence
                .iter()
                .any(|(path, _)| path == &format!("{base}.operator"))
            {
                break;
            }
            let op = int(get(&evidence, &format!("{base}.operator"))) as u8;
            let expected = int(get(&evidence, &format!("{base}.pending_a")));
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let a = add(&mut state, "A", 200, 0);
            let mut arg =
                ArgValue::new(slot("CG", "A"), Value::Int(if op == 2 { -30 } else { 30 }));
            arg.offset = matches!(op, 1 | 2);
            arg.compound = op;
            state.apply_cg_parts(b"A", None, &[arg], 1, None, None);
            assert_eq!(i64::from(state.nodes[&a].layer.pending_alpha), expected);
            assert_eq!(state.nodes[&a].layer.alpha, 200, "operator {op}");
        }
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 200, 0);
        let mut arg = ArgValue::new(slot("CG", "A"), Value::Int(0));
        arg.compound = 4;
        state.apply_cg_parts(b"A", None, &[arg], 1, None, None);
        assert_eq!(i64::from(state.nodes[&a].layer.pending_alpha), 200);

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
        let layer = &state.nodes[&b].layer;
        assert_eq!(
            i64::from(layer.pending_visible),
            int(get(&evidence, &format!("{base}.B.pending_e")))
        );
        assert_eq!(
            i64::from(layer.pending_visible_dirty),
            int(get(&evidence, &format!("{base}.B.pending_e_flag")))
        );
        assert_eq!(
            info(&state, b"B", "E"),
            nested_u8(get(&evidence, &format!("{base}.info_B")))[0] as i64
        );
        assert_eq!(
            info(&state, b"B", "A"),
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
            assert_eq!(
                int(get(&evidence, &format!("{base}.loads"))),
                0,
                "no loader call"
            );
            let args = nested_u8(get(&evidence, &format!("{base}.args")));
            let mut params: Vec<(&str, EngineValue, bool)> = Vec::new();
            for &kw in &args[1..] {
                params.push((if kw == 2 { "A" } else { "Z" }, intv(0), false));
            }
            let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
            let before = state.nodes.len();
            cg(&mut state, b"X", &params);
            assert_eq!(
                state.nodes.len(),
                before,
                "{base}: A and Z do not create a node"
            );
            assert!(
                state.preload_pending.is_empty(),
                "{base}: nothing is loaded"
            );
        }
        assert_eq!(int(get(&evidence, "cgend_id_release_path.return")), 0);
        assert_eq!(
            int(get(&evidence, "cgend_id_release_path.refcount_after")),
            0
        );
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

#[test]
fn cgact_command_vectors_match_0474_handler() {
    use yu_model::event::{ArgValue, Domain, VmEvent};
    use yu_test_support::evidence::{get, int, ints, nested_u8};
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
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::yscm::Command {
                name: "CGACT".into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(matches!(*n, "ID" | "ID2")),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let slot = |n: &str| {
        table
            .params("CGACT")
            .unwrap()
            .iter()
            .position(|p| p.name == n)
            .unwrap() as u8
    };
    let act = |state: &mut GfxState, args: &[(&str, Value)]| {
        let args: Vec<ArgValue> = args
            .iter()
            .map(|(k, v)| ArgValue::new(slot(k), v.clone()))
            .collect();
        state.consume_events(&[VmEvent::DomainCall {
            frame: 1,
            domain: Domain::Graphics,
            name: "CGACT".into(),
            args,
            script: None,
            pc: None,
        }]);
    };
    let fill = nested_u8(get(&evidence, "rectpaint3_reversed_region.pixels"))[..4]
        .try_into()
        .unwrap();
    let fresh = || {
        let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
        let a = add(&mut state, "A", 256, 0);
        let b = add(&mut state, "B", 256, 1);
        for id in [&a, &b] {
            let l = Arc::make_mut(&mut state.nodes.get_mut(id).expect("layer").layer);
            l.fill = Some(fill);
            l.kind = LayerKind::Image {
                size: Some(SizeU32 {
                    width: 2,
                    height: 2,
                }),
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
        state
            .diagnostics()
            .iter()
            .all(|d| d.severity != "Unimplemented"),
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
    let snapshots: Vec<Vec<i64>> = get(
        &evidence,
        "raw_reversed_region_with_operation.coordinate_snapshots",
    )
    .trim()
    .trim_start_matches('[')
    .trim_end_matches(']')
    .split("],[")
    .map(|group| {
        group
            .split(',')
            .map(|v| v.parse().expect("coordinate"))
            .collect()
    })
    .collect();
    assert_eq!(
        snapshots.last().unwrap(),
        &raw.to_vec(),
        "the coordinates stay raw"
    );
    assert_eq!(
        int(get(&evidence, "raw_reversed_region_with_operation.flag7e")),
        0
    );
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
        state
            .image_log
            .iter()
            .map(|op| op.action.name())
            .collect::<Vec<_>>()
    );
    assert_eq!(
        state.nodes[&a].layer.image_size(),
        Some(SizeU32 {
            width: 4,
            height: 4
        }),
        "SIZE SX=4 SY=4"
    );
    assert!(
        !state.nodes[&a].layer.alpha_aware,
        "RECTPAINT3 never ran, so no flag"
    );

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
        Some(SizeU32 {
            width: 2,
            height: 2
        })
    );
    assert!(
        !state.nodes[&a].layer.alpha_aware,
        "RECTPAINT3 never ran, so no flag"
    );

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
    assert!(
        state.nodes[&a].layer.alpha_aware,
        "the flag follows the command"
    );
    assert!(state.diagnostics().is_empty(), "{:?}", state.diagnostics());

    for case in ["size_flag_copy_set", "size_flag_copy_clear"] {
        let source_flag = int(get(&evidence, &format!("{case}.source_flag7e"))) != 0;
        let target_flag = int(get(&evidence, &format!("{case}.target_flag7e"))) != 0;
        assert_eq!(target_flag, source_flag, "{case}");
        assert_eq!(
            ints(get(&evidence, &format!("{case}.size"))),
            vec![4, 4],
            "{case}"
        );
        let (mut state, a, b) = fresh();
        Arc::make_mut(&mut state.nodes.get_mut(&a).expect("source").layer).alpha_aware =
            source_flag;
        Arc::make_mut(&mut state.nodes.get_mut(&b).expect("target").layer).alpha_aware =
            !source_flag;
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
            Some(SizeU32 {
                width: 4,
                height: 4
            }),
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
        assert_eq!(
            game, harness,
            "{name}: the game harness constant is the mapped twin"
        );
    }
}

#[test]
fn group_sxsy_commits_pending_ea_before_compose() {
    use yu_test_support::evidence::{get, int, nested_u8};
    let evidence = evidence!("render_frame_timing_vectors.flat.tsv");
    let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
        name: name.into(),
        argc: params.len() as u8,
        args: params
            .iter()
            .map(|n| yu_format::yscm::Arg {
                name: (*n).into(),
                flag: u8::from(*n == "ID"),
                kind: 0,
            })
            .collect(),
    };
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![command("CG", &["ID", "E", "A", "X", "Y", "Z", "SX", "SY"])],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let cg = |state: &mut GfxState, id: &[u8], params: &[(&str, i64)]| {
        state.apply_cg_resolved(
            id,
            None,
            &params
                .iter()
                .map(|(k, v)| (std::rc::Rc::from(*k), EngineValue::Int(*v), false))
                .collect::<Vec<_>>(),
        );
    };
    cg(&mut state, b"G/", &[("SX", 2), ("SY", 2), ("Z", 20)]);
    state.apply_cg_resolved(
        b"G/C",
        None,
        &[
            (
                std::rc::Rc::from("FILE"),
                EngineValue::Str(b"img".to_vec()),
                false,
            ),
            (std::rc::Rc::from("SX"), EngineValue::Int(2), false),
            (std::rc::Rc::from("SY"), EngineValue::Int(2), false),
            (std::rc::Rc::from("Z"), EngineValue::Int(5), false),
        ],
    );
    let child = path::normalize(b"G/C", None, false).path;
    {
        let l = Arc::make_mut(&mut state.nodes.get_mut(&child).expect("child").layer);
        l.fill = Some([100, 100, 100, 255]);
        l.kind = LayerKind::Image {
            size: Some(SizeU32 {
                width: 2,
                height: 2,
            }),
        };
        l.alpha_aware = false;
        l.set_pending_alpha(128, false);
    }
    cg(&mut state, b"G/", &[("SX", 3)]);
    assert_eq!(
        i64::from(state.nodes[&child].layer.alpha),
        int(get(
            &evidence,
            "group_sxsy_early_commit_and_compose.child_live_alpha_after_cg"
        )),
        "the child's pending alpha is live right after the command"
    );
    assert!(!state.nodes[&child].layer.pending_alpha_dirty);
    let events = get(
        &evidence,
        "group_sxsy_early_commit_and_compose.events_during_cg_group_sx",
    );
    let flush = events.find("ea_flush_0x426c74").expect("flush event");
    let compose = events.find("compose_0x421911").expect("compose event");
    assert!(flush < compose, "the flush precedes the compose");
    let size = nested_u8(get(
        &evidence,
        "group_sxsy_early_commit_and_compose.group_size",
    ));
    assert_eq!(size, [3, 2]);
    assert_eq!(
        nested_u8(get(
            &evidence,
            "group_sxsy_early_commit_and_compose.group_pixel0"
        )),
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
    assert_eq!(
        get(&diff, "twins.cginfo"),
        get(&check, "derived.cginfo_handler.game")
    );
}

#[test]
fn cginfo_color_reads_packed_pixels_and_rejects_outside() {
    use yu_test_support::evidence::{get, int};
    struct R6Sampler;
    impl TextureSampler for R6Sampler {
        fn size(&mut self, _: &TextureRef) -> Option<SizeU32> {
            Some(SizeU32 {
                width: 2,
                height: 2,
            })
        }
        fn sample(&mut self, _: &TextureRef, x: i64, y: i64) -> Option<[u8; 4]> {
            Some(match (x, y) {
                (0, 0) => [0x33, 0x22, 0x11, 0x00],
                (1, 0) => [0x66, 0x55, 0x44, 0x80],
                (0, 1) => [0x80, 0x80, 0x80, 0x00],
                (1, 1) => [0xcc, 0xbb, 0xaa, 0x00],
                _ => [0, 0, 0, 0],
            })
        }
    }
    let evidence = evidence!("render_residual_vectors.flat.tsv");
    let params = ["ID", "COLOR", "SET", "SET2"];
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![yu_format::yscm::Command {
                name: "CGINFO".into(),
                argc: params.len() as u8,
                args: params
                    .iter()
                    .map(|n| yu_format::yscm::Arg {
                        name: (*n).into(),
                        flag: u8::from(*n == "ID"),
                        kind: 0,
                    })
                    .collect(),
            }],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(16, 16)));
    let id = add(&mut state, "L", 256, 0);
    let l = Arc::make_mut(&mut state.nodes.get_mut(&id).expect("layer").layer);
    l.kind = LayerKind::Image {
        size: Some(SizeU32 {
            width: 2,
            height: 2,
        }),
    };
    l.transform.x = 0.0;
    l.transform.y = 0.0;
    let slot = |n: &str| {
        state
            .params
            .params("CGINFO")
            .unwrap()
            .iter()
            .position(|p| p.name == n)
            .unwrap() as u8
    };
    let q = |state: &GfxState, x: i64, y: i64| {
        state
            .query_info_with(
                "CGINFO",
                &[
                    yu_model::event::ArgValue {
                        slot: slot("ID"),
                        value: Value::Str(b"L".to_vec()),
                        offset: false,
                        compound: 0,
                        reference: None,
                    },
                    yu_model::event::ArgValue {
                        slot: slot("COLOR"),
                        value: Value::Int(1),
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
                ],
                Some(&mut R6Sampler),
            )
            .unwrap()
    };
    let base = "r6_cginfo_color";
    let query = |name: &str| -> (i64, i64) {
        let (x, y) = get(&evidence, &format!("{base}.{name}.query"))
            .trim()
            .trim_start_matches('[')
            .trim_end_matches(']')
            .split_once(',')
            .expect("pair");
        (x.trim().parse().unwrap(), y.trim().parse().unwrap())
    };
    let _ = int(get(&evidence, &format!("{base}.in_0_0.value")));
    for name in [
        "in_0_0",
        "in_1_0",
        "in_0_1_transparent_grey",
        "in_1_1",
        "oob_neg_x",
        "oob_neg_y",
        "oob_x_eq_w",
        "oob_y_eq_h",
    ] {
        let (x, y) = query(name);
        let expected = int(get(&evidence, &format!("{base}.{name}.value")));
        match q(&state, x, y) {
            Value::Int(v) => assert_eq!(v, expected, "{name} at ({x},{y})"),
            other => panic!("{name}: {other:?}"),
        }
    }
    assert_eq!(
        int(get(&evidence, &format!("{base}.world_offset_10_20.value"))),
        -1
    );
    assert_eq!(
        get(
            &evidence,
            "r6_save_thumbnail.tiny_2x2.pixels_byte_identical"
        ),
        "true"
    );
    assert_eq!(
        get(
            &evidence,
            "r6_save_thumbnail.euphoria_112x84.pixels_byte_identical"
        ),
        "true"
    );
}

#[test]
fn dirty_rect_propagation_reference_matches_0474_and_the_game_build() {
    use yu_test_support::evidence::{get, ints};
    for evidence in [
        evidence!("render_dirty_vectors.flat.tsv"),
        evidence!("render_dirty_vectors_game.flat.tsv"),
    ] {
        #[derive(Clone, Copy, Debug, PartialEq)]
        struct Rect {
            x: i32,
            y: i32,
            x2: i32,
            y2: i32,
        }
        impl Rect {
            fn union(self, o: Self) -> Self {
                Self {
                    x: self.x.min(o.x),
                    y: self.y.min(o.y),
                    x2: self.x2.max(o.x2),
                    y2: self.y2.max(o.y2),
                }
            }
        }
        fn propagate(
            parent: Rect,
            existing: Option<Rect>,
            cx: i32,
            cy: i32,
            cw: i32,
            ch: i32,
        ) -> Option<Rect> {
            let inside_x = parent.x2 - parent.x + 1;
            let inside_y = parent.y2 - parent.y + 1;
            if cx >= inside_x || cy >= inside_y {
                return existing;
            }
            let child = Rect {
                x: cx,
                y: cy,
                x2: cx + cw - 1,
                y2: cy + ch - 1,
            };
            Some(existing.map_or(child, |e| e.union(child)))
        }
        let recorded = |path: &str| -> Rect {
            let v = ints(get(&evidence, path));
            Rect {
                x: v[0] as i32,
                y: v[1] as i32,
                x2: v[2] as i32,
                y2: v[3] as i32,
            }
        };
        let valid = |path: &str| ints(get(&evidence, path))[0] == 1;
        let bounds = Rect {
            x: 0,
            y: 0,
            x2: 7,
            y2: 7,
        };
        for (case, cx, cy) in [
            ("child_inside", 2, 3),
            ("overhang_not_clipped", 6, 6),
            ("outside_start_skipped", 8, 0),
            ("negative_origin_kept", -2, 1),
        ] {
            let got = propagate(bounds, None, cx, cy, 4, 4);
            assert_eq!(got.is_some(), valid(&format!("{case}.valid")), "{case}");
            if let Some(got) = got {
                assert_eq!(got, recorded(&format!("{case}.rect")), "{case}");
                assert_eq!(
                    ints(get(&evidence, &format!("{case}.count"))),
                    [1],
                    "{case}"
                );
            } else {
                assert_eq!(
                    ints(get(&evidence, &format!("{case}.count"))),
                    [0],
                    "{case}: skipped"
                );
            }
        }
        let union = propagate(bounds, propagate(bounds, None, 2, 3, 4, 4), 1, 5, 2, 2).unwrap();
        assert_eq!(union, recorded("two_children_union.rect"));
        let parent_at = |px: i32, py: i32| Rect {
            x: px,
            y: py,
            x2: px + 15,
            y2: py + 15,
        };
        let grandparent = Rect {
            x: 0,
            y: 0,
            x2: 31,
            y2: 31,
        };
        for (case, px, py, cx, cy) in [
            ("ancestor_uses_own_bounds", 2, 3, 1, 1),
            ("ancestor_outside_skipped", 100, 50, 2, 3),
        ] {
            let parent = parent_at(px, py);
            let child = propagate(parent, None, cx, cy, 4, 4).unwrap();
            assert_eq!(
                child,
                recorded(&format!("{case}.parent.rect")),
                "{case} parent"
            );
            let grand = propagate(grandparent, None, px, py, 16, 16);
            assert_eq!(
                grand.is_some(),
                valid(&format!("{case}.grandparent.valid")),
                "{case}"
            );
            if let Some(grand) = grand {
                assert_eq!(
                    grand,
                    recorded(&format!("{case}.grandparent.rect")),
                    "{case} grandparent"
                );
            }
        }
        assert_eq!(
            ints(get(
                &evidence,
                "touch_marks_node_and_ancestors.parent.subtree"
            )),
            [1]
        );
        assert_eq!(
            ints(get(
                &evidence,
                "touch_marks_node_and_ancestors.child.subtree"
            )),
            [0]
        );
    }
    let diff = evidence!("render_dirty_vectors_game_diff.flat.tsv");
    for case in [
        "child_inside",
        "overhang_not_clipped",
        "outside_start_skipped",
        "negative_origin_kept",
        "two_children_union",
        "ancestor_uses_own_bounds",
        "ancestor_outside_skipped",
        "touch_marks_node_and_ancestors",
    ] {
        assert_eq!(get(&diff, &format!("{case}.identical")), "true", "{case}");
    }
    assert_eq!(get(&diff, "identical_cases"), "8");
}

#[test]
fn fontinfo_and_windowinfo_match_0474_vectors() {
    use yu_model::event::ArgValue;
    use yu_test_support::evidence::{get, int};
    let evidence = evidence!("p1_word_font_math_win_vectors.flat.tsv");
    let command = |name: &str, params: &[&str]| yu_format::yscm::Command {
        name: name.into(),
        argc: params.len() as u8,
        args: params
            .iter()
            .map(|n| yu_format::yscm::Arg {
                name: (*n).into(),
                flag: 0,
                kind: 0,
            })
            .collect(),
    };
    let table = ParamTable::new(
        YscmTable::from_format(yu_format::yscm::CommandTable {
            version: 474,
            commands: vec![
                command(
                    "FONTINFO",
                    &["NO", "ANTIALIASING", "COLOR", "COLOR2", "SX", "SY", "LET"],
                ),
                command(
                    "WINDOWINFO",
                    &[
                        "NO",
                        "EXIST",
                        "E",
                        "ACTIVE",
                        "SX",
                        "SY",
                        "FULLSCREEN",
                        "FULLSCREEN2",
                        "LET",
                    ],
                ),
            ],
            messages: Vec::new(),
            key_table: Box::new([0; yu_format::yscm::KEY_TABLE_BYTES]),
        })
        .unwrap(),
    );
    let mut state = GfxState::new(table.clone(), GfxConfig::new(Viewport::new(1024, 768)));
    let slot = |cmd: &str, n: &str| {
        table
            .params(cmd)
            .unwrap()
            .iter()
            .position(|p| p.name == n)
            .unwrap() as u8
    };
    state.style.size_x = 24;
    state.style.size_y = 26;
    state.style.color = 0xab_cdef;
    state.style.color2 = Some(0x12_3456);
    state.style.antialias = true;
    state
        .windows
        .entry(0)
        .or_insert_with(|| WindowState::new(0, None))
        .fullscreen_button = 1;
    for (field, flag) in [
        ("ANTIALIASING", "ANTIALIASING"),
        ("COLOR", "COLOR"),
        ("COLOR2", "COLOR2"),
        ("SX", "SX"),
        ("SY", "SY"),
    ] {
        let base = format!("p1_3_fontinfo.{field}");
        let value = match state
            .query_info(
                "FONTINFO",
                &[ArgValue::new(slot("FONTINFO", flag), Value::Int(1))],
            )
            .unwrap()
        {
            Value::Int(v) => v,
            other => panic!("{field}: {other:?}"),
        };
        assert_eq!(
            value,
            int(get(&evidence, &format!("{base}.val"))),
            "FONTINFO {field}"
        );
        assert_eq!(int(get(&evidence, &format!("{base}.ret"))), 0);
    }
    for (key, no, flag) in [
        ("exist_win0", 0, "EXIST"),
        ("exist_win1_missing", 1, "EXIST"),
        ("e_win0", 0, "E"),
        ("active_win0", 0, "ACTIVE"),
        ("sx_win0", 0, "SX"),
        ("sy_win0", 0, "SY"),
        ("fullscreen_win0", 0, "FULLSCREEN"),
        ("fullscreen2_win0", 0, "FULLSCREEN2"),
    ] {
        let base = format!("p1_4_windowinfo.{key}");
        let value = match state
            .query_info(
                "WINDOWINFO",
                &[
                    ArgValue::new(slot("WINDOWINFO", "NO"), Value::Int(no)),
                    ArgValue::new(slot("WINDOWINFO", flag), Value::Int(1)),
                ],
            )
            .unwrap()
        {
            Value::Int(v) => v,
            other => panic!("{key}: {other:?}"),
        };
        assert_eq!(
            value,
            int(get(&evidence, &format!("{base}.val"))),
            "WINDOWINFO {flag} on window {no}"
        );
    }
}

#[test]
fn load_image_layer_matches_0474_vectors() {
    use yu_test_support::evidence::{get, int, ints, nested_u8};
    let evidence = evidence!("load_command_vectors.flat.tsv");
    assert_eq!(int(get(&evidence, "image_load.return")), 0);
    let size = nested_u8(get(&evidence, "image_load.size"));
    let pixels = nested_u8(get(&evidence, "image_load.pixels"));
    assert_eq!(pixels.len(), 16, "a 2x2 BGRA image");
    let mut state = state();
    let a = add(&mut state, "A", 256, 0);
    let b = add(&mut state, "B", 256, 1);
    {
        let la = Arc::make_mut(&mut state.nodes.get_mut(&a).expect("A").layer);
        la.set_pending_alpha(128, false);
        la.set_pending_visible(false);
        let lb = Arc::make_mut(&mut state.nodes.get_mut(&b).expect("B").layer);
        lb.fill = Some([5, 6, 7, 8]);
    }
    let before_b = (*state.nodes[&b].layer).clone();
    assert!(state.set_layer_asset(
        &a,
        b"load:x.sd:0:A".to_vec(),
        SizeU32 {
            width: u32::try_from(size[0]).unwrap(),
            height: u32::try_from(size[1]).unwrap(),
        },
    ));
    let la = &state.nodes[&a].layer;
    assert_eq!(
        la.image_size(),
        Some(SizeU32 {
            width: u32::try_from(size[0]).unwrap(),
            height: u32::try_from(size[1]).unwrap(),
        })
    );
    assert_eq!(ints(get(&evidence, "image_load.size")), vec![2, 2]);
    assert_eq!(
        i64::from(la.visible),
        int(get(&evidence, "image_load.live_e"))
    );
    assert_eq!(
        i64::from(la.alpha),
        int(get(&evidence, "image_load.live_a"))
    );
    assert_eq!(
        i64::from(la.pending_visible_dirty),
        int(get(&evidence, "image_load.pending_e_flag"))
    );
    assert_eq!(
        i64::from(la.pending_alpha_dirty),
        int(get(&evidence, "image_load.pending_a_flag"))
    );
    assert_eq!(
        get(&evidence, "image_load.saved_header_e_a_ignored"),
        "true"
    );
    assert_eq!(get(&evidence, "image_load.other_layer_unchanged"), "true");
    assert_eq!(before_b, *state.nodes[&b].layer, "layer B untouched");
    let base = "image_load.unchanged_runtime_state";
    for (key, value) in [
        ("pc", 256),
        ("if_depth", 3),
        ("loop_depth", 4),
        ("gosub_depth", 2),
        ("wait_frames", 9),
        ("wait_deadline", 1234),
        ("text_68", 7),
        ("keylast", 65),
        ("mouselast", 1),
        ("menu_code", 99),
    ] {
        assert_eq!(int(get(&evidence, &format!("{base}.{key}"))), value);
        assert_eq!(
            int(get(
                &evidence,
                &format!("variable_load.unchanged_runtime_state.{key}")
            )),
            value
        );
    }
    assert_eq!(int(get(&evidence, "variable_load.restored_int")), 0x123456);
}

#[test]
fn load_command_vectors_are_identical_on_the_game_build() {
    use yu_test_support::evidence::get;
    let sdk = evidence!("load_command_vectors.flat.tsv");
    let game = evidence!("load_command_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("load_command_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    assert_eq!(get(&diff, "identical_cases"), "2");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.load"), get(&check, "handlers.40.game"));
}

#[test]
fn group_canvas_history_vectors_match_the_game_build() {
    use yu_test_support::evidence::{get, nested_u8};

    let sdk = evidence!("group_canvas_history_vectors.flat.tsv");
    let game = evidence!("group_canvas_history_vectors_game.flat.tsv");
    assert_eq!(sdk.len(), game.len());
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("group_canvas_history_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "10");
    assert_eq!(get(&diff, "differing_leaves"), "0");

    let initial = nested_u8(get(&sdk, "hide_child.frames.0.canvas_pixels"));
    assert_eq!(initial.len(), 4 * 4 * 4);
    assert!(initial.chunks_exact(4).all(|px| px == [0, 0, 255, 255]));
    let cleared = nested_u8(get(&sdk, "hide_child.frames.1.canvas_pixels"));
    assert_eq!(cleared.len(), 4 * 4 * 4);
    assert!(cleared.iter().all(|byte| *byte == 0));
    assert_eq!(get(&sdk, "hide_child.frames.1.dirty.count"), "1");
}
