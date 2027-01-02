use yu_gfx::error;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::TextureRef;
use yu_gfx::op::CopyKind;
use yu_gfx::op::Op;
use yu_gfx::pass::PassTarget;
use yu_gfx::path;
use yu_gfx::state::CopyOffsetPair;
use yu_test_support::evidence;

use crate::support::add;
use crate::support::apply_cg_named_test;
use crate::support::screen_layer_ids;
use crate::support::state;

#[test]
fn unsized_set_is_never_composed() {
    use yu_test_support::evidence::get;
    use yu_test_support::evidence::int;
    use yu_test_support::evidence::ints;

    let sdk = evidence!("unsized_set_vectors.flat.tsv");
    let game = evidence!("unsized_set_vectors_game.flat.tsv");
    for (path, value) in &sdk {
        assert_eq!(get(&game, path), value, "{path}");
    }
    let diff = evidence!("unsized_set_vectors_game_diff.flat.tsv");
    assert_eq!(get(&diff, "identical_cases"), "14");
    assert_eq!(get(&diff, "differing_leaves"), "0");
    let check = evidence!("sdk_game_address_check.flat.tsv");
    assert_eq!(get(&diff, "twins.cginfo"), get(&check, "derived.cginfo_handler.game"));
    assert_eq!(get(&diff, "twins.lookup"), get(&check, "code.lookup.generated"));
    assert_eq!(get(&diff, "twins.cg"), get(&check, "handlers.1.game"));
    for case in ["unsized", "explicit_0x0", "unsized_e0", "unsized_a128"] {
        let base = format!("{case}.");
        assert_eq!(int(get(&sdk, &format!("{base}pixels.red"))), 0, "{case}");
        assert_eq!(int(get(&sdk, &format!("{base}pixels.green"))), 16, "{case}");
        assert_eq!(get(&sdk, &format!("{base}jobs.0.child")), "\"BG\"", "{case}");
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
    assert_eq!(ints(get(&sdk, "child_of_missing_set.errors")), [100230, 100240]);
    assert_eq!(int(get(&sdk, "child_of_missing_set.root_children")), 0);
    for name in ["no_params", "z_only", "sx_sy_no_z", "z_sx_no_sy", "z_sy_no_sx"] {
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
        assert_eq!(ints(get(&sdk, &format!("{base}.errors"))), [101280], "{name}");
        assert_eq!(get(&sdk, &format!("{base}.group.exists")), "false", "{name}");
    }
    assert_eq!(
        ints(get(&sdk, "child_missing_parent.missing_set_with_z.errors")),
        [100230, 100230]
    );
    assert_eq!(int(get(&sdk, "child_missing_parent.missing_set_with_z.layers")), 0);
    assert_eq!(
        ints(get(&sdk, "child_missing_parent.parent_is_image.errors")),
        [100230, 100230]
    );
    assert_eq!(get(&sdk, "child_missing_parent.parent_is_image.child_exists"), "false");
    for name in ["0x0", "0x2", "2x0", "no_sx_sy"] {
        let base = format!("cg_created_cases.{name}");
        assert_eq!(int(get(&sdk, &format!("{base}.pixels.green"))), 16, "{name}");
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
    assert_eq!(get(&sdk, "cg_created_cases.2x2_empty.child.exists"), "false");
    assert_eq!(int(get(&sdk, "cg_created_cases.2x2_empty.pixels.transparent")), 4);
    assert_eq!(int(get(&sdk, "cg_created_cases.created_cginfo.sx.value")), 0);
    assert_eq!(int(get(&sdk, "cg_created_cases.created_cginfo.sy.value")), 0);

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
        apply_cg_named_test(&mut st, b"G/", None, &params(&extra));
        assert!(
            !st.tree.nodes.contains_key(&path::normalize(b"G/", None, true).path),
            "{extra:?}: no group without Z, SX and SY"
        );
    }
    let mut st = state();
    apply_cg_named_test(
        &mut st,
        b"G/",
        None,
        &params(&[("Z", iv(1)), ("SX", iv(0)), ("SY", iv(0))]),
    );
    let g = path::normalize(b"G/", None, true).path;
    assert!(st.tree.nodes.contains_key(&g), "Z, SX and SY create the set");
    assert_eq!(st.query_layer_size(&st.tree.nodes[&g].layer, true).unwrap(), 0);
    apply_cg_named_test(
        &mut st,
        b"G/A",
        None,
        &[
            (std::rc::Rc::from("FILE"), EngineValue::Str(Vec::new()), false),
            (std::rc::Rc::from("Z"), iv(1), false),
            (std::rc::Rc::from("E"), iv(1), false),
            (std::rc::Rc::from("A"), iv(256), false),
        ],
    );
    let a = path::normalize(b"G/A", None, false).path;
    assert!(st.tree.nodes.contains_key(&a), "a child of an unsized set exists");
    let frame = st.frame();
    assert!(
        !screen_layer_ids(&frame).contains(&a.display()),
        "neither the unsized set nor its child is drawn"
    );
    assert!(st.diag.diagnostics().iter().all(|d| d.severity != "Recoverable"));
    for (label, file) in [
        ("file_empty", vec![("FILE", EngineValue::Str(Vec::new()))]),
        ("file_image", vec![("FILE", EngineValue::Str(b"red".to_vec()))]),
        ("rid", vec![("RID", iv(1))]),
    ] {
        let mut extra = vec![("Z", iv(1)), ("SX", iv(2)), ("SY", iv(2))];
        extra.extend(file);
        let mut st = state();
        apply_cg_named_test(&mut st, b"G/", None, &params(&extra));
        assert!(!st.tree.nodes.contains_key(&g), "{label}: rejected on a group");
        assert!(st.diag.diagnostics().iter().any(|d| d.code == error::code::LAYER_KIND));
    }
    let mut st = state();
    apply_cg_named_test(&mut st, b"G/A", None, &empty());
    assert!(!st.tree.nodes.contains_key(&a), "missing parent set rejects CG");
    assert!(
        st.diag
            .diagnostics()
            .iter()
            .any(|d| d.code == error::code::LAYER_MISSING && d.detail.contains("0x18786"))
    );
    let mut st = state();
    apply_cg_named_test(
        &mut st,
        b"G",
        None,
        &params(&[("FILE", EngineValue::Str(Vec::new())), ("Z", iv(1))]),
    );
    apply_cg_named_test(&mut st, b"G/A", None, &empty());
    assert!(!st.tree.nodes.contains_key(&a), "image parent rejects child CG");
    let mut st = state();
    st.create_image(
        &path::normalize(b"A", None, false).path,
        TextureRef::SolidBlack1x1,
        None,
    );
    let source = path::normalize(b"A", None, false).path;
    let dest = path::normalize(b"G/A", None, false).path;
    st.cgact_copy(
        CopyKind::Copy2,
        &source,
        &dest,
        CopyOffsetPair {
            x: None,
            y: None,
            x2: None,
            y2: None,
        },
    );
    assert!(
        !st.tree.nodes.contains_key(&dest),
        "CGACT does not create an implicit parent set"
    );
    assert!(
        st.diag
            .diagnostics()
            .iter()
            .any(|d| d.code == error::code::LAYER_MISSING && d.detail.contains("0x18786"))
    );

    let scene = |sized: bool| {
        let mut state = state();
        let g = LayerId::new(b":/W0/G");
        state.create_group(&g);
        if sized {
            apply_cg_named_test(
                &mut state,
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
        state.query_layer_size(&state.tree.nodes[&g].layer, true).unwrap(),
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
    assert_eq!(state.query_layer_size(&state.tree.nodes[&g].layer, false).unwrap(), 2);
    let frame = state.frame();
    let offscreen = frame
        .passes
        .iter()
        .find(|p| p.target == PassTarget::Offscreen(g.clone()))
        .expect("a sized set composes its children into its canvas");
    assert!(offscreen.ops.iter().any(|op| matches!(op, Op::Layer(l) if l.id == a)));
    let screen = frame
        .passes
        .iter()
        .find(|p| p.target == PassTarget::Screen)
        .expect("the screen pass");
    assert!(
        screen
            .ops
            .iter()
            .any(|op| matches!(op, Op::Group(draw) if draw.offscreen == g))
    );
}
