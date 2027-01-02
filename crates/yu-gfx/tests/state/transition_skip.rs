use std::rc::Rc;

use yu_gfx::frame::CompositorFrame;
use yu_gfx::layer::EngineValue;
use yu_gfx::layer::LayerId;
use yu_gfx::layer::LayerKind;
use yu_gfx::layer::SizeU32;
use yu_gfx::op::Op;
use yu_gfx::pass::PassTarget;
use yu_gfx::state::GfxState;

use crate::support::add;
use crate::support::apply_cg_named_test;
use crate::support::state;

fn sized_group(state: &mut GfxState, id: &LayerId) {
    state.create_group(id);
    let layer = Rc::make_mut(&mut state.tree.nodes.get_mut(id).expect("group").layer);
    layer.kind = LayerKind::Group {
        size: Some(SizeU32 { width: 8, height: 8 }),
    };
}

fn screen_draws(frame: &CompositorFrame, id: &LayerId) -> bool {
    frame
        .passes
        .iter()
        .filter(|pass| pass.target == PassTarget::Screen)
        .flat_map(|pass| pass.ops.iter())
        .any(|op| match op {
            Op::Layer(layer) => layer.id == *id,
            Op::Group(draw) => draw.layer.id == *id,
            Op::Transition(draw) => draw.layer.id == *id,
            _ => false,
        })
}

fn set_transition(state: &mut GfxState, id: &[u8], tid: &[u8], t: i64, ta: i64) -> bool {
    let path = LayerId::new(format!(":/W0/{}", String::from_utf8_lossy(id)).into_bytes());
    set_transition_at(state, id, &path, tid, t, ta)
}

fn set_transition_at(state: &mut GfxState, id: &[u8], path: &LayerId, tid: &[u8], t: i64, ta: i64) -> bool {
    apply_cg_named_test(
        state,
        id,
        None,
        &[
            (Rc::from("TID"), EngineValue::Str(tid.to_vec()), false),
            (Rc::from("T"), EngineValue::Int(t), false),
            (Rc::from("TA"), EngineValue::Int(ta), false),
        ],
    );
    let layer = &state.tree.nodes.get(path).expect("layer").layer;
    let transition = layer.transition.as_ref().expect("T/TID/TA create a transition");
    transition
        .tid
        .as_ref()
        .is_some_and(|mask| state.tree.nodes.contains_key(mask))
}

#[test]
fn transition_with_t_zero_skips_layer_when_mask_layer_is_missing() {
    let mut state = state();
    let background = add(&mut state, "BG", 256, 10);
    let fade = add(&mut state, "FADE", 256, 20);
    assert!(!set_transition(&mut state, b"FADE", b"MISSING", 0, 4));

    let frame = state.frame();
    assert!(
        !screen_draws(&frame, &fade),
        "T == 0 hides the layer before the mask is resolved"
    );
    assert!(screen_draws(&frame, &background));
}

#[test]
fn transition_with_t_zero_skips_layer_when_mask_layer_exists() {
    let mut state = state();
    let background = add(&mut state, "BG", 256, 10);
    let fade = add(&mut state, "FADE", 256, 20);
    let _mask = add(&mut state, "MASK", 256, 1);
    assert!(set_transition(&mut state, b"FADE", b"MASK", 0, 4));

    let frame = state.frame();
    assert!(!screen_draws(&frame, &fade));
    assert!(screen_draws(&frame, &background));
}

#[test]
fn transition_with_partial_progress_keeps_layer_when_mask_layer_is_missing() {
    let mut state = state();
    let fade = add(&mut state, "FADE", 256, 20);
    assert!(!set_transition(&mut state, b"FADE", b"MISSING", 128, 4));

    let frame = state.frame();
    assert!(screen_draws(&frame, &fade));
}

#[test]
fn transition_without_tid_keeps_layer_at_t_zero() {
    let mut state = state();
    let fade = add(&mut state, "FADE", 256, 20);
    apply_cg_named_test(
        &mut state,
        b"FADE",
        None,
        &[
            (Rc::from("TID"), EngineValue::Str(Vec::new()), false),
            (Rc::from("T"), EngineValue::Int(0), false),
            (Rc::from("TA"), EngineValue::Int(4), false),
        ],
    );

    let frame = state.frame();
    assert!(screen_draws(&frame, &fade));
}

#[test]
fn group_transition_with_t_zero_skips_group_when_mask_layer_is_missing() {
    let mut state = state();
    let group = LayerId::new(b":/W0/G");
    sized_group(&mut state, &group);
    let _child = add(&mut state, "G/IMG", 256, 0);
    let background = add(&mut state, "BG", 256, 30);
    assert!(!set_transition_at(&mut state, b"G/", &group, b"MISSING", 0, 4));

    let frame = state.frame();
    assert!(!screen_draws(&frame, &group));
    assert!(screen_draws(&frame, &background));
}
