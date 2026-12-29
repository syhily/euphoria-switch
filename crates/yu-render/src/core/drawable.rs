use std::collections::BTreeMap;

use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::PassTarget;
use yu_gfx::TextureRef;

pub fn frame_has_drawable_output(frame: &CompositorFrame) -> bool {
    if frame.text_layout.is_some() || !frame.text_draws.is_empty() {
        return true;
    }
    let mut offscreen_drawable: BTreeMap<&LayerId, bool> = BTreeMap::new();
    for pass in &frame.passes {
        match &pass.target {
            PassTarget::Offscreen(id) => {
                let drawable = pass.ops.iter().any(|op| op_predict_drawable(op, &offscreen_drawable));
                offscreen_drawable.insert(id, drawable);
            }
            PassTarget::Screen => {
                if pass.ops.iter().any(|op| op_predict_drawable(op, &offscreen_drawable)) {
                    return true;
                }
            }
            PassTarget::Texture(_) => {}
        }
    }
    false
}

fn op_predict_drawable(op: &Op, offscreens: &BTreeMap<&LayerId, bool>) -> bool {
    if !matches!(op.status(), OpStatus::Executable) {
        return false;
    }
    match op {
        Op::Layer(layer) => layer_predict_drawable(layer, offscreens),
        Op::Group(group) => group.layer.visible && offscreens.get(&group.offscreen).copied().unwrap_or(false),
        Op::Transition(transition) => {
            transition.layer.visible
                && matches!(
                    transition.from,
                    TextureRef::Asset(_) | TextureRef::SolidBlack1x1 | TextureRef::Movie { .. }
                )
        }
        Op::Mask(_) | Op::Copy(_) | Op::Image(_) => false,
    }
}

fn layer_predict_drawable(layer: &Layer, offscreens: &BTreeMap<&LayerId, bool>) -> bool {
    if !layer.visible {
        return false;
    }
    match &layer.texture {
        TextureRef::Asset(_) | TextureRef::Movie { .. } => true,
        TextureRef::SolidBlack1x1 => true,
        TextureRef::Offscreen(id) => offscreens.get(id).copied().unwrap_or(false),
        TextureRef::Snapshot(_) | TextureRef::None => false,
    }
}
