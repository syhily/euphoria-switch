use crate::CopySource;
use crate::layer::LayerId;
use crate::op::Op;
use crate::state::GfxState;
use crate::state::frame::ProbeCache;

impl GfxState {
    pub(crate) fn collect_composited<'a>(
        &'a self,
        roots: impl Iterator<Item = &'a LayerId>,
        _cache: &mut ProbeCache<'_>,
    ) -> rustc_hash::FxHashSet<&'a LayerId> {
        let mut out = rustc_hash::FxHashSet::default();
        let mut stack: Vec<(&'a LayerId, bool)> = roots.map(|id| (id, true)).collect();
        while let Some((id, is_root)) = stack.pop() {
            let Some(node) = self.nodes.get(id) else {
                continue;
            };
            let keep = if node.layer.is_group() {
                is_root || node.layer.visible
            } else {
                node.layer.visible && node.layer.alpha > 0
            };
            if !node.children.is_empty() {
                let children = self.child_order(node);
                for child in children.iter() {
                    if let Some((key, _)) = self.nodes.get_key_value(child) {
                        stack.push((key, false));
                    }
                }
            }
            if keep {
                out.insert(id);
            }
        }
        out
    }

    pub(crate) fn for_each_op_layer<'a>(op: &'a Op, mut f: impl FnMut(&'a LayerId)) {
        match op {
            Op::Layer(layer) => {
                f(&layer.id);
                if let Some(mask) = &layer.mask {
                    f(mask);
                }
            }
            Op::Group(group) => {
                f(&group.layer.id);
                f(&group.offscreen);
                if let Some(mask) = &group.layer.mask {
                    f(mask);
                }
            }
            Op::Transition(t) => {
                f(&t.layer.id);
                if let Some(id) = &t.from_layer {
                    f(id);
                }
                if let Some(id) = t.tid.as_ref() {
                    f(id);
                }
                if let Some(id) = &t.to_layer {
                    f(id);
                }
                if let Some(mask) = &t.layer.mask {
                    f(mask);
                }
            }
            Op::Mask(m) => {
                f(&m.layer.id);
                f(&m.mask);
            }
            Op::Copy(c) => {
                f(&c.dest);
                match &c.source {
                    CopySource::Layer(id) | CopySource::Group(id) | CopySource::Screen(id) => f(id),
                }
            }
            Op::Image(i) => {
                f(&i.source);
                if let Some(id) = &i.source2 {
                    f(id);
                }
                if let Some(id) = &i.source3 {
                    f(id);
                }
                if let Some(target) = &i.target {
                    f(target);
                }
            }
        }
    }
}
