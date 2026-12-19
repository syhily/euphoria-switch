use std::sync::Arc;

use yu_gfx::frame::CompositorFrame;
use yu_gfx::frame::Viewport;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::SizeU32;
use yu_gfx::layer::TextureRef;
use yu_gfx::op::Op;
use yu_gfx::pass::PassTarget;
use yu_gfx::path;
use yu_gfx::state::config::GfxConfig;
use yu_gfx::state::frame::ProbeCache;
use yu_gfx::state::*;
use yu_gfx::table::ParamTable;
use yu_model::tables::YscmTable;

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

pub(super) fn add(state: &mut GfxState, name: &str, alpha: i16, z: i64) -> LayerId {
    let id = LayerId::new(format!(":/W0/{name}").into_bytes());
    state.create_image(&id, TextureRef::SolidBlack1x1, Some(SizeU32 { width: 8, height: 8 }));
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

pub(super) fn screen_layer_ids(frame: &CompositorFrame) -> Vec<String> {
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
    assert_eq!(replay.iter().map(|l| &l.id).collect::<Vec<_>>(), [&bottom, &top]);
    assert!(replay.iter().all(|l| Arc::ptr_eq(l, &state.nodes[&l.id].layer)));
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
