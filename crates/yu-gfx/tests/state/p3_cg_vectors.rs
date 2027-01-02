use std::rc::Rc;

use yu_gfx::error;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::state::GfxState;
use yu_model::event::ArgValue;
use yu_model::value::Value;
use yu_test_support::evidence;
use yu_test_support::evidence::get;
use yu_test_support::evidence::int;
use yu_test_support::evidence::ints;
use yu_test_support::evidence::nested_u8;

use crate::p3_support::layer_path;
use crate::p3_support::state;
use crate::p3_support::table;
use crate::support::apply_cg_named_test;

fn name(text: &str) -> std::rc::Rc<str> {
    std::rc::Rc::from(text)
}

fn cg(state: &mut GfxState, id: &[u8], params: &[(&str, EngineValue)]) {
    apply_cg_named_test(
        state,
        id,
        None,
        &params
            .iter()
            .map(|(k, v)| (name(k), v.clone(), false))
            .collect::<Vec<_>>(),
    );
}

fn has_diag(state: &GfxState, code: &str) -> bool {
    state.diag.diagnostics().iter().any(|d| d.code == code)
}

#[test]
fn p3_cg_vectors_match_0474_handler() {
    let evidence = evidence!("p3_cg_vectors.flat.tsv");
    assert_eq!(int(get(&evidence, "creation.file_missing_z.ret")), 4294967295);
    assert_eq!(ints(get(&evidence, "creation.file_missing_z.errors")), vec![100240]);
    assert_eq!(get(&evidence, "creation.file_missing_z.layer.exists"), "false");
    assert_eq!(
        nested_u8(get(&evidence, "creation.empty_file.layer.pixels")),
        vec![128, 128, 128, 0]
    );
    assert_eq!(get(&evidence, "creation.empty_file.loader_calls"), "[]");
    assert_eq!(int(get(&evidence, "creation.empty_file.layer.w")), 1);
    assert_eq!(int(get(&evidence, "creation.empty_file.layer.h")), 1);
    assert_eq!(get(&evidence, "file_rebind.pending_preserved"), "true");
    for field in ["pending_e", "pending_e_flag", "pending_a", "pending_a_flag"] {
        assert_eq!(
            int(get(&evidence, &format!("file_rebind.before.{field}"))),
            int(get(&evidence, &format!("file_rebind.after.{field}"))),
            "{field}: FILE rebind preserves pending state"
        );
    }
    assert_eq!(get(&evidence, "rid.ret"), "0");
    assert_eq!(get(&evidence, "rid.same_image_object"), "true");
    assert_eq!(get(&evidence, "rid.same_buffer"), "true");
    assert_eq!(int(get(&evidence, "rid.a.refcount")), 2);
    assert_eq!(int(get(&evidence, "rid.b.refcount")), 2);
    for (op, pending) in [(0, 30), (1, 230), (2, 170), (3, 256), (4, 6)] {
        let base = format!("alpha_operators.operators.op_{op}");
        assert_eq!(int(get(&evidence, &format!("{base}.live_a"))), 200);
        assert_eq!(
            int(get(&evidence, &format!("{base}.pending_a"))),
            pending,
            "A operator {op}"
        );
    }
    assert_eq!(int(get(&evidence, "alpha_operators.divide_by_zero.pending_a")), 200);
    assert_eq!(int(get(&evidence, "alpha_record_bytes.int_type0_assign.type_word")), 0);
    for (key, word, pending) in [
        ("int_type0_assign", "0", 30),
        ("int_type0_add", "256", 230),
        ("float_type2_assign", "2", 30),
    ] {
        let base = format!("alpha_record_bytes.{key}");
        assert_eq!(get(&evidence, &format!("{base}.type_word")), word, "{key}");
        assert_eq!(int(get(&evidence, &format!("{base}.pending_a"))), pending, "{key}");
    }
    assert_eq!(int(get(&evidence, "mask_properties.mask_properties.t")), 128);
    assert_eq!(int(get(&evidence, "mask_properties.mask_properties.ta")), 64);
    assert_eq!(
        get(&evidence, "mask_properties.mask_properties.tid").trim_matches('"'),
        "M"
    );

    let mut st = state();
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(b"img".to_vec())),
            ("Z", EngineValue::Int(7)),
            ("E", EngineValue::Int(1)),
            ("A", EngineValue::Int(128)),
        ],
    );
    let a = layer_path("A");
    let layer = st.tree.layer(&a).expect("FILE + Z creates the layer");
    assert_eq!(layer.texture, TextureRef::Asset(std::sync::Arc::from(&b"img"[..])));
    assert_eq!(layer.z, 7);
    assert_eq!(layer.alpha, 256);
    assert!(layer.pending_visible && layer.pending_visible_dirty);
    assert_eq!(layer.pending_alpha, 128);
    assert!(layer.pending_alpha_dirty);
    assert_eq!(st.assets.asset_size(b"img"), Some(SizeU32 { width: 2, height: 2 }));

    for extra in [
        vec![("A", EngineValue::Int(0))],
        vec![("A", EngineValue::Int(0)), ("Z", EngineValue::Int(1))],
        vec![("Z", EngineValue::Int(1))],
    ] {
        let mut st = state();
        cg(&mut st, b"missing", &extra);
        assert!(!st.tree.nodes.contains_key(&layer_path("missing")));
    }

    let mut st = state();
    cg(&mut st, b"A", &[("FILE", EngineValue::Str(b"img".to_vec()))]);
    assert!(!st.tree.nodes.contains_key(&layer_path("A")));
    assert!(has_diag(&st, error::code::IMAGE_Z_MISSING));

    let mut st = state();
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(b"img".to_vec())),
            ("Z", EngineValue::Int(1)),
            ("E", EngineValue::Int(1)),
            ("A", EngineValue::Int(128)),
        ],
    );
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(Vec::new())),
            ("Z", EngineValue::Int(1)),
            ("E", EngineValue::Int(1)),
        ],
    );
    let layer = st.tree.layer(&layer_path("A")).expect("empty file layer");
    assert_eq!(layer.fill, Some([128, 128, 128, 0]));
    assert_eq!(layer.image_size(), Some(SizeU32 { width: 1, height: 1 }));

    let mut st = state();
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(b"img".to_vec())),
            ("Z", EngineValue::Int(1)),
            ("E", EngineValue::Int(1)),
        ],
    );
    cg(
        &mut st,
        b"A",
        &[("E", EngineValue::Int(0)), ("A", EngineValue::Int(128))],
    );
    let before = st.tree.layer(&layer_path("A")).unwrap().clone();
    cg(&mut st, b"A", &[("FILE", EngineValue::Str(b"other".to_vec()))]);
    let after = st.tree.layer(&layer_path("A")).unwrap();
    assert_eq!(after.texture, TextureRef::Asset(std::sync::Arc::from(&b"other"[..])));
    assert_eq!(after.pending_visible, before.pending_visible);
    assert_eq!(after.pending_visible_dirty, before.pending_visible_dirty);
    assert_eq!(after.pending_alpha, before.pending_alpha);
    assert_eq!(after.pending_alpha_dirty, before.pending_alpha_dirty);
    assert!(!after.pending_visible);
    assert_eq!(after.pending_alpha, 128);

    let mut st = state();
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(b"img".to_vec())),
            ("Z", EngineValue::Int(1)),
            ("E", EngineValue::Int(1)),
        ],
    );
    cg(
        &mut st,
        b"B",
        &[
            ("RID", EngineValue::Str(b"A".to_vec())),
            ("Z", EngineValue::Int(2)),
            ("E", EngineValue::Int(1)),
        ],
    );
    assert!(!st.tree.nodes.contains_key(&layer_path("B")));
    assert!(has_diag(&st, error::code::IMAGE_RID_UNSUPPORTED));

    let a_slot = table()
        .params("CG")
        .unwrap()
        .iter()
        .position(|p| p.name == "A")
        .unwrap() as u8;
    for (op, pending) in [(0, 30), (1, 230), (2, 170), (3, 256), (4, 6)] {
        let mut st = state();
        let a = layer_path("A");
        st.create_image(&a, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 4, height: 4 }));
        let layer = Rc::make_mut(&mut st.tree.nodes.get_mut(&a).unwrap().layer);
        layer.alpha = 200;
        let mut arg = ArgValue::new(a_slot, Value::Int(if op == 2 { -30 } else { 30 }));
        arg.offset = matches!(op, 1 | 2);
        arg.compound = op;
        st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
        assert_eq!(
            i64::from(st.tree.nodes[&a].layer.pending_alpha),
            pending,
            "operator {op}"
        );
        assert_eq!(st.tree.nodes[&a].layer.alpha, 200);
    }
    let mut st = state();
    let a = layer_path("A");
    st.create_image(&a, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 4, height: 4 }));
    Rc::make_mut(&mut st.tree.nodes.get_mut(&a).unwrap().layer).alpha = 200;
    let mut arg = ArgValue::new(a_slot, Value::Int(0));
    arg.compound = 4;
    st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
    assert_eq!(st.tree.nodes[&a].layer.pending_alpha, 200);

    let mut st = state();
    let a = layer_path("A");
    st.create_image(&a, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 4, height: 4 }));
    Rc::make_mut(&mut st.tree.nodes.get_mut(&a).unwrap().layer).alpha = 200;
    let arg = ArgValue::new(a_slot, Value::Float(30.7));
    st.apply_cg_parts(b"A", None, &[arg], 1, None, None);
    assert_eq!(st.tree.nodes[&a].layer.pending_alpha, 30);

    let mut st = state();
    cg(
        &mut st,
        b"A",
        &[
            ("FILE", EngineValue::Str(b"img".to_vec())),
            ("Z", EngineValue::Int(1)),
            ("T", EngineValue::Int(128)),
            ("TID", EngineValue::Str(b"M".to_vec())),
            ("TA", EngineValue::Int(64)),
        ],
    );
    let t = st
        .tree
        .nodes
        .get(&layer_path("A"))
        .unwrap()
        .layer
        .transition
        .as_ref()
        .expect("T/TID/TA create a transition");
    assert_eq!((t.t, t.ta), (128, 64));
    assert_eq!(t.tid_raw.as_deref(), Some(b"M".as_slice()));
}
