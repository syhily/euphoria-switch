use std::rc::Rc;

use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerStatus;
use crate::op::Op;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::frame::ProbeCache;
use crate::transition::MaskTransform;
use crate::transition::TransitionDraw;

impl GfxState {
    pub(crate) fn transition_skips_layer(layer: &Layer) -> bool {
        let Some(t) = layer.transition.as_ref() else {
            return false;
        };
        let Some(tid) = t.tid.as_ref() else {
            return false;
        };
        // 474 compositor pre-check (0x421b52): a non-empty TID with T == 0 skips the layer before the
        // mask image is resolved (docs/reverse/12-rendering-and-compositor.md §8.4).
        !tid.0.is_empty() && t.fade_value().is_some() && t.t == 0
    }

    pub(crate) fn surface_producers(&self) -> rustc_hash::FxHashSet<&LayerId> {
        let mut produced = rustc_hash::FxHashSet::default();
        for image in &self.image_log {
            if image.status == OpStatus::Executable {
                produced.insert(image.target.as_ref().unwrap_or(&image.source));
            }
        }
        for copy in &self.copy_log {
            if copy.status == OpStatus::Executable {
                produced.insert(&copy.dest);
            }
        }
        produced
    }

    pub(crate) fn op_for_layer<'a>(&'a self, layer: &'a Rc<Layer>, cache: &mut ProbeCache<'a>) -> Op {
        if let Some(t) = &layer.transition
            && let (Some(fade), Some(tid)) = (t.fade_value(), t.tid.as_ref())
        {
            let from = layer.texture.clone();
            let to = self.transition_pair(tid, cache);
            if let Some(to) = to {
                let mut l = Rc::clone(layer);
                Rc::make_mut(&mut l).set_texture_status(LayerStatus::Executable);

                let to_base = self.transition_mask_base(tid, cache);

                let mask_transform = if to_base.is_some() {
                    self.transition_mask_transform(tid, cache)
                } else {
                    MaskTransform::default()
                };
                return Op::Transition(TransitionDraw {
                    from,
                    to: Some(to),
                    to_base,
                    fade,
                    t: t.t,
                    ta: t.ta,
                    tid: t.tid.clone(),
                    from_layer: Some(layer.id.clone()),
                    to_layer: Some(tid.clone()),
                    mask_transform,
                    layer: l,
                });
            }
        }

        Op::Layer(Rc::clone(layer))
    }
}
