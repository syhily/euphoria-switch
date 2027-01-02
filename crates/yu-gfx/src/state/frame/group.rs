use std::rc::Rc;

use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerStatus;
use crate::layer::TextureRef;
use crate::op::Op;
use crate::state::GfxState;
use crate::state::frame::ProbeCache;
use crate::transition::MaskTransform;
use crate::transition::TransitionDraw;

impl GfxState {
    pub(crate) fn group_has_visible_content<'a>(&'a self, id: &'a LayerId, cache: &mut ProbeCache<'a>) -> bool {
        if let Some(hit) = cache.visible.get(id) {
            return *hit;
        }
        let result = self.group_has_visible_content_uncached(id);
        cache.visible.insert(id, result);
        result
    }

    pub(crate) fn group_has_visible_content_uncached(&self, id: &LayerId) -> bool {
        let Some(node) = self.tree.nodes.get(id) else {
            return false;
        };
        let mut stack: Vec<&LayerId> = node.children.iter().collect();
        let mut seen = rustc_hash::FxHashSet::default();
        while let Some(c) = stack.pop() {
            if !seen.insert(c) {
                continue;
            }
            let Some(n) = self.tree.nodes.get(c) else {
                continue;
            };
            if n.layer.is_group() {
                if n.layer.visible {
                    stack.extend(n.children.iter());
                }
            } else {
                if n.layer.visible && !matches!(n.layer.texture, TextureRef::None) {
                    return true;
                }

                stack.extend(n.children.iter());
            }
        }
        false
    }

    pub(crate) fn group_transition_op<'a>(
        &'a self,
        id: &'a LayerId,
        layer: &'a Rc<Layer>,
        cache: &mut ProbeCache<'a>,
    ) -> Option<Op> {
        let t = layer.transition.as_ref()?;
        let fade = t.fade_value()?;
        let tid = t.tid.as_ref()?;
        let to = self.transition_pair(tid, cache)?;
        let mut l = Rc::clone(layer);
        Rc::make_mut(&mut l).set_texture_status(LayerStatus::Executable);
        Some(Op::Transition(TransitionDraw {
            from: TextureRef::Offscreen(id.clone()),
            to: Some(to),
            to_base: None,
            fade,
            t: t.t,
            ta: t.ta,
            tid: t.tid.clone(),
            from_layer: Some(id.clone()),
            to_layer: Some(tid.clone()),
            mask_transform: MaskTransform::default(),
            layer: l,
        }))
    }
}
