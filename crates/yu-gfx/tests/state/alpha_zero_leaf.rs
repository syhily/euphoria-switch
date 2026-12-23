use std::rc::Rc;

use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::path;
use yu_gfx::state::GfxState;

use crate::support::add;
use crate::support::apply_cg_named_test;
use crate::support::screen_layer_ids;
use crate::support::state;

#[test]
fn missing_cg_property_writes_do_not_create_layers() {
    let mut state = state();
    let before = state.nodes.len();
    for (index, name) in ["E", "A", "X", "Y", "Z", "MODE"].into_iter().enumerate() {
        let raw = format!("MISSING{index}");
        apply_cg_named_test(
            &mut state,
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
    apply_cg_named_test(
        &mut state,
        b"EMPTY",
        None,
        &[
            (std::rc::Rc::from("FILE"), EngineValue::Str(Vec::new()), false),
            (std::rc::Rc::from("E"), EngineValue::Int(1), false),
            (std::rc::Rc::from("Z"), EngineValue::Int(1), false),
        ],
    );
    let path = path::normalize(b"EMPTY", None, false).path;
    let layer = state.layer(&path).expect("FILE='' creates the layer");
    assert!(matches!(layer.texture, TextureRef::SolidBlack1x1));
    assert_eq!(layer.image_size(), Some(SizeU32 { width: 1, height: 1 }));
    assert_eq!(layer.fill, Some([128, 128, 128, 0]));
}

#[test]
fn root_layer_tracks_removal_recreation_and_alpha() {
    let mut state = state();
    let root = LayerId::new(b":/OVERLAY");
    let initial_roots = state.nodes.values().filter(|n| n.parent.is_none()).count();
    assert!(state.layer(&root).is_none());

    state.create_group(&root);
    assert_eq!(
        state.nodes.values().filter(|n| n.parent.is_none()).count(),
        initial_roots + 1
    );
    assert!(roots_contains(&state, &root));

    state.remove_subtree(&root);
    assert_eq!(
        state.nodes.values().filter(|n| n.parent.is_none()).count(),
        initial_roots
    );
    assert!(state.layer(&root).is_none());

    state.create_image(&root, TextureRef::SolidBlack1x1, None);
    Rc::make_mut(&mut state.nodes.get_mut(&root).unwrap().layer).alpha = 0;
    assert_eq!(state.nodes.get(&root).unwrap().layer.alpha, 0);

    Rc::make_mut(&mut state.nodes.get_mut(&root).unwrap().layer).alpha = 256;
    assert_eq!(state.nodes.get(&root).unwrap().layer.alpha, 256);
    assert!(roots_contains(&state, &root));
}

fn roots_contains(state: &GfxState, id: &LayerId) -> bool {
    state.nodes.get(id).is_some_and(|node| node.parent.is_none())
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
    assert_eq!(replay.iter().map(|l| &l.id).collect::<Vec<_>>(), [&bottom, &top]);
    assert!(replay.iter().all(|l| Rc::ptr_eq(l, &state.nodes[&l.id].layer)));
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

    Rc::make_mut(&mut state.nodes.get_mut(&hidden).expect("layer").layer).alpha = 256;
    state.invalidate_order(&hidden);
    let frame = state.frame();
    let ops = screen_layer_ids(&frame);
    assert_eq!(
        ops,
        vec![shown.display(), hidden.display()],
        "after display it sorts after visible layers by (z, seq)"
    );
}
