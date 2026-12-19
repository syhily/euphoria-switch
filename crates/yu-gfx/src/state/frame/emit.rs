use std::sync::Arc;

use crate::frame::Clear;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::LayerStatus;
use crate::layer::TextureRef;
use crate::op::Op;
use crate::op::OpStatus;
use crate::pass::Pass;
use crate::pass::PassTarget;
use crate::state::GfxState;
use crate::state::frame::ProbeCache;
use crate::transition::MaskTransform;
use crate::transition::TransitionDraw;
impl GfxState {
    pub(crate) fn build_group_passes<'a>(
        &'a self,
        out: &mut Vec<Pass>,
        emitted: &mut rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        let mut order: Vec<&'a LayerId> = Vec::new();
        let mut stack: Vec<(&'a LayerId, bool)> = self
            .sorted_children(None, cache)
            .iter()
            .rev()
            .map(|&id| (id, false))
            .collect();
        while let Some((id, expanded)) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            if expanded {
                if node.layer.is_group() {
                    order.push(id);
                }
                continue;
            }
            if node.layer.is_group() {
                stack.push((id, true));
            }
            if node.children.is_empty() {
                continue;
            }
            for &child in self.sorted_children(Some(id), cache).iter().rev() {
                stack.push((child, false));
            }
        }

        let main = self
            .windows
            .get(&0)
            .and_then(|w| w.layer_set.as_ref())
            .unwrap_or(&self.config.main_layer_set);
        for id in order {
            if id == main {
                continue;
            }

            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let size = self.set_canvas_size(id, &node.layer);
            if size.width == 0 || size.height == 0 {
                continue;
            }
            let mut ops = Vec::new();
            self.emit_children_ops(id, &mut ops, emitted, produced, cache);
            if ops.is_empty() && !(node.layer.visible && node.layer.alpha > 0) {
                continue;
            }
            out.push(Pass {
                target: PassTarget::Offscreen(id.clone()),
                ops,
                clear: Some(Clear::explicit([0, 0, 0, 0])),
            });
            emitted.insert(id);
        }
    }

    pub(crate) fn emit_node_ops<'a>(
        &'a self,
        id: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        let Some(node) = self.nodes.get(id) else {
            return;
        };
        if node.layer.is_group() {
            if node.layer.visible && emitted.contains(id) {
                if let Some(op) = self.group_transition_op(id, &node.layer, cache) {
                    out.push(op);
                } else {
                    out.push(Op::Group(crate::op::GroupDraw {
                        layer: Arc::clone(&node.layer),
                        offscreen: id.clone(),
                    }));
                }
            }
            return;
        }
        self.emit_image_subtree(id, out, emitted, produced, cache);
    }

    pub(crate) fn emit_children_ops<'a>(
        &'a self,
        parent: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        for &child in self.sorted_children(Some(parent), cache).iter() {
            self.emit_node_ops(child, out, emitted, produced, cache);
        }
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

    pub(crate) fn emit_image_subtree<'a>(
        &'a self,
        id: &'a LayerId,
        out: &mut Vec<Op>,
        emitted: &rustc_hash::FxHashSet<&'a LayerId>,
        produced: &rustc_hash::FxHashSet<&'a LayerId>,
        cache: &mut ProbeCache<'a>,
    ) {
        enum Frame<'a> {
            Enter(&'a LayerId),
            Group(&'a LayerId),
            Emit(&'a LayerId),
        }
        let mut stack = vec![Frame::Enter(id)];
        while let Some(frame) = stack.pop() {
            match frame {
                Frame::Enter(id) => {
                    let Some(_node) = self.nodes.get(id) else {
                        continue;
                    };
                    stack.push(Frame::Emit(id));
                    for &child in self.sorted_children(Some(id), cache).iter().rev() {
                        if self.nodes.get(child).is_some_and(|n| n.layer.is_group()) {
                            stack.push(Frame::Group(child));
                        } else {
                            stack.push(Frame::Enter(child));
                        }
                    }
                }
                Frame::Group(id) => {
                    let Some(node) = self.nodes.get(id) else {
                        continue;
                    };
                    if node.layer.visible && emitted.contains(id) {
                        if let Some(op) = self.group_transition_op(id, &node.layer, cache) {
                            out.push(op);
                        } else {
                            out.push(Op::Group(crate::op::GroupDraw {
                                layer: Arc::clone(&node.layer),
                                offscreen: id.clone(),
                            }));
                        }
                    }
                }
                Frame::Emit(id) => {
                    let Some(node) = self.nodes.get(id) else {
                        continue;
                    };

                    let has_surface = !matches!(node.layer.texture, TextureRef::None) || produced.contains(id);
                    if node.layer.visible && has_surface && node.layer.alpha > 0 {
                        out.push(self.op_for_layer(&node.layer, cache));
                    }
                }
            }
        }
    }

    pub(crate) fn op_for_layer<'a>(&'a self, layer: &'a Arc<Layer>, cache: &mut ProbeCache<'a>) -> Op {
        if !layer.parts.is_empty() {
            let mut l = Arc::clone(layer);
            Arc::make_mut(&mut l).set_texture_status(LayerStatus::Unimplemented("gfx.parts.unsupported"));
            return Op::Layer(l);
        }

        if let Some(t) = &layer.transition {
            if let (Some(fade), Some(tid)) = (t.fade_value(), t.tid.as_ref()) {
                let from = layer.texture.clone();
                let to = self.transition_pair(tid, cache);
                if let Some(to) = to {
                    let mut l = Arc::clone(layer);
                    Arc::make_mut(&mut l).set_texture_status(LayerStatus::Executable);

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
        }

        Op::Layer(Arc::clone(layer))
    }
}
