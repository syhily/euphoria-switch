use std::rc::Rc;

use yu_gfx::layer::LayerId;
use yu_gfx::layer::LayerKind;
use yu_gfx::layer::SizeU32;
use yu_gfx::op::Op;
use yu_gfx::pass::PassTarget;
use yu_gfx::state::GfxState;

use crate::support::add;
use crate::support::state;

fn sized_group(state: &mut GfxState, id: &LayerId) {
    state.create_group(id);
    let layer = Rc::make_mut(&mut state.tree.nodes.get_mut(id).expect("group").layer);
    layer.kind = LayerKind::Group {
        size: Some(SizeU32 { width: 8, height: 8 }),
    };
}

#[test]
fn image_leaves_keep_alpha_filtering_inside_a_group() {
    let mut state = state();
    let group = LayerId::new(b":/W0/G");
    sized_group(&mut state, &group);
    let hidden = add(&mut state, "G/HIDDEN", 0, 0);
    let shown = add(&mut state, "G/VISIBLE", 256, 1);

    let frame = state.frame();
    let group_pass = frame
        .passes
        .iter()
        .find(|p| p.target == PassTarget::Offscreen(group.clone()))
        .expect("a visible child keeps the group pass");
    assert!(
        matches!(
            group_pass.ops.as_slice(),
            [Op::Layer(layer)] if layer.id == shown
        ),
        "only the visible leaf is drawn into the group"
    );
    assert!(
        group_pass
            .ops
            .iter()
            .all(|op| !matches!(op, Op::Layer(layer) if layer.id == hidden)),
        "an A=0 leaf must not be drawn into the group"
    );
    let screen = frame
        .passes
        .iter()
        .find(|p| p.target == PassTarget::Screen)
        .expect("the screen pass");
    assert!(
        screen
            .ops
            .iter()
            .any(|op| matches!(op, Op::Group(draw) if draw.offscreen == group))
    );
}

#[test]
fn nested_group_pass_precedes_parent_and_is_drawn_once() {
    let mut state = state();
    let parent = LayerId::new(b":/W0/P");
    sized_group(&mut state, &parent);
    let image = add(&mut state, "P/IMG", 256, 0);
    let nested = LayerId::new(b":/W0/P/IMG/C");
    sized_group(&mut state, &nested);
    let leaf = add(&mut state, "P/IMG/C/IMG", 256, 0);

    let frame = state.frame();
    let passes = &frame.passes;
    let index = |target: &LayerId| {
        passes
            .iter()
            .position(|p| p.target == PassTarget::Offscreen(target.clone()))
            .expect("missing group pass")
    };
    let child = index(&nested);
    let outer = index(&parent);
    assert!(child < outer, "the nested group pass precedes its parent");
    assert!(matches!(
        passes[child].ops.as_slice(),
        [Op::Layer(layer)] if layer.id == leaf
    ));
    assert!(matches!(
        passes[outer].ops.as_slice(),
        [Op::Group(g), Op::Layer(layer)] if g.offscreen == nested && layer.id == image
    ));
    let draws = passes
        .iter()
        .flat_map(|p| p.ops.iter())
        .filter(|op| matches!(op, Op::Group(g) if g.offscreen == nested))
        .count();
    assert_eq!(draws, 1, "the nested group is composed once");
}
