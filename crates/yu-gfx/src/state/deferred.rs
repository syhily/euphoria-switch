use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::op::CopyKind;
use crate::op::ImageAction;
use crate::state::GfxState;
use crate::state::cgact::copy::CopyOffsetPair;

#[derive(Clone, Debug)]
pub(crate) struct DeferredImage {
    pub name: String,
    pub action: ImageAction,
    pub source: LayerId,
    pub target: Option<LayerId>,
    pub set: Option<EngineValue>,
    pub set2: Option<EngineValue>,
    pub set_str: Option<Vec<u8>>,
    pub sx: Option<f64>,
    pub sy: Option<f64>,
    pub x: Option<f64>,
    pub y: Option<f64>,
    pub x2: Option<f64>,
    pub y2: Option<f64>,
    pub region_from_fixed: bool,
}

#[derive(Clone, Debug)]
pub(crate) struct DeferredCopy {
    pub kind: CopyKind,
    pub source: LayerId,
    pub dest: LayerId,
    pub offsets: CopyOffsetPair,
}

#[derive(Clone, Debug)]
pub(crate) enum DeferredOp {
    Image(Box<DeferredImage>),
    Copy(Box<DeferredCopy>),
}

impl GfxState {
    pub(crate) fn defer_image(&mut self, input: &crate::op::ImageOpInput<'_>) {
        self.surfaces
            .deferred_ops
            .push(DeferredOp::Image(Box::new(DeferredImage {
                name: input.name.to_owned(),
                action: input.action.clone(),
                source: input.source.clone(),
                target: input.target.clone(),
                set: input.set.clone(),
                set2: input.set2.clone(),
                set_str: input.set_str.clone(),
                sx: input.sx,
                sy: input.sy,
                x: input.x,
                y: input.y,
                x2: input.x2,
                y2: input.y2,
                region_from_fixed: input.region_from_fixed,
            })));
    }

    pub(crate) fn defer_copy(&mut self, kind: CopyKind, source: &LayerId, dest: &LayerId, offsets: CopyOffsetPair) {
        self.surfaces.deferred_ops.push(DeferredOp::Copy(Box::new(DeferredCopy {
            kind,
            source: source.clone(),
            dest: dest.clone(),
            offsets,
        })));
    }

    pub fn retry_pending_ops(&mut self) {
        self.retry_deferred_ops();
    }

    pub fn pending_op_count(&self) -> usize {
        self.surfaces.deferred_ops.len()
    }

    pub(crate) fn subtree_has_deferred_ops(&self, root: &LayerId) -> bool {
        let mut stack = vec![root.clone()];
        while let Some(id) = stack.pop() {
            if self.has_deferred_ops(&id) {
                return true;
            }
            if let Some(node) = self.tree.nodes.get(&id) {
                stack.extend(self.child_order(node).iter().cloned());
            }
        }
        false
    }

    pub(crate) fn has_deferred_ops(&self, id: &LayerId) -> bool {
        self.surfaces.deferred_ops.iter().any(|op| match op {
            DeferredOp::Image(image) => &image.source == id || image.target.as_ref() == Some(id),
            DeferredOp::Copy(copy) => &copy.source == id || &copy.dest == id,
        })
    }

    pub(crate) fn retry_deferred_ops(&mut self) {
        if self.surfaces.deferred_ops.is_empty() {
            return;
        }
        let pending = std::mem::take(&mut self.surfaces.deferred_ops);
        for op in pending {
            match op {
                DeferredOp::Image(image) => {
                    if self.layer_surface(&image.source).is_none()
                        || image.target.as_ref().is_some_and(|t| !self.tree.nodes.contains_key(t))
                    {
                        self.surfaces.deferred_ops.push(DeferredOp::Image(image));
                        continue;
                    }
                    let crate::state::deferred::DeferredImage {
                        name,
                        action,
                        source,
                        target,
                        set,
                        set2,
                        set_str,
                        sx,
                        sy,
                        x,
                        y,
                        x2,
                        y2,
                        region_from_fixed,
                    } = *image;
                    self.cgact_image(crate::op::ImageOpInput {
                        name: &name,
                        action,
                        source,
                        target,
                        set,
                        set2,
                        set_str,
                        sx,
                        sy,
                        x,
                        y,
                        x2,
                        y2,
                        region_from_fixed,
                    });
                }
                DeferredOp::Copy(copy) => {
                    if !self.tree.nodes.contains_key(&copy.dest)
                        || !self.tree.nodes.get(&copy.source).is_some_and(|n| n.layer.is_group())
                            && self.layer_surface(&copy.source).is_none()
                    {
                        self.surfaces.deferred_ops.push(DeferredOp::Copy(copy));
                        continue;
                    }
                    if !self.cgact_copy_inner(
                        crate::state::cgact::copy::CopyRequest::Retry(&copy),
                        &copy.source,
                        &copy.dest,
                        copy.offsets.clone(),
                    ) {
                        self.surfaces.deferred_ops.push(DeferredOp::Copy(copy));
                    }
                }
            }
        }
    }
}
