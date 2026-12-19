use std::collections::BTreeSet;

use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::op::ImageOp;
use crate::op::OpStatus;
use crate::state::GfxState;

impl GfxState {
    pub(crate) fn retry_deferred_image_ops(&mut self) {
        let touches = |op: &ImageOp| {
            let mut reads = vec![op.source.clone()];
            reads.extend(op.source2.iter().cloned());
            reads.extend(op.source3.iter().cloned());
            let writes = vec![op.target.clone().unwrap_or_else(|| op.source.clone())];
            (reads, writes)
        };
        let overlaps = |a: &(Vec<LayerId>, Vec<LayerId>), b: (Vec<LayerId>, Vec<LayerId>)| {
            a.0.iter()
                .chain(&a.1)
                .any(|layer| b.0.contains(layer) || b.1.contains(layer))
        };

        let mut blocked: Vec<(Vec<LayerId>, Vec<LayerId>)> = Vec::new();
        let mut index = 0;
        while index < self.image_log.len() {
            let op = self.image_log[index].clone();
            let retryable = op.status == OpStatus::Executable
                && self.nodes.contains_key(&op.source)
                && op.target.as_ref().is_none_or(|t| self.nodes.contains_key(t));
            if !retryable {
                index += 1;
                continue;
            }
            let layers = touches(&op);
            if blocked.iter().any(|earlier| overlaps(earlier, touches(&op))) {
                blocked.push(layers);
                index += 1;
                continue;
            }
            let target = op.target.clone().unwrap_or_else(|| op.source.clone());
            let mut later: Vec<ImageOp> = Vec::new();
            let mut position = index + 1;
            while position < self.image_log.len() {
                let candidate = touches(&self.image_log[position]);
                if overlaps(&layers, candidate) {
                    let deferred = self.image_log.remove(position);
                    self.index_forget_image(&deferred);
                    later.push(deferred);
                } else {
                    position += 1;
                }
            }
            let removed = self.image_log.remove(index);
            self.index_forget_image(&removed);
            let max_seq = self.image_log.iter().map(|op| op.seq).max().unwrap_or(0);

            let baked = self.baked_images.borrow_mut().remove(&target);
            self.cgact_image(crate::op::ImageOpInput {
                name: "CGACT",
                action: op.action,
                source: op.source.clone(),
                target: op.target.clone(),
                set: op.set.clone(),
                set2: op.set2.clone(),
                set_str: op.set_str.clone(),
                sx: op.sx,
                sy: op.sy,
                x: op.x,
                y: op.y,
                x2: op.x2,
                y2: op.y2,
                region_from_fixed: op.region_from_fixed,
            });
            let mut requeued = false;
            while self.image_log.last().is_some_and(|op| op.seq > max_seq) {
                let requeued_op = self.image_log.pop().expect("re-queued operation");
                self.index_forget_image(&requeued_op);
                requeued = true;
            }
            if requeued {
                self.baked_images
                    .borrow_mut()
                    .extend(baked.map(|entry| (target, entry)));
                later.push(removed);
                blocked.push(layers);
            }
            later.sort_by_key(|op| op.seq);
            for deferred in later {
                let position = self.image_log[index..]
                    .iter()
                    .position(|next| next.seq > deferred.seq)
                    .map_or(self.image_log.len(), |at| index + at);
                self.image_log.insert(position, deferred);
                let restored = self.image_log[position].clone();
                self.index_note_image(&restored);
            }
        }
    }

    pub(crate) fn compact_baked_image_log(&mut self) {
        const COMPACT_MIN: usize = 4_096;
        if self.image_log.len() < COMPACT_MIN || self.frame % 60 != 0 {
            return;
        }
        let protected: rustc_hash::FxHashSet<LayerId> = self
            .nodes
            .values()
            .filter_map(|n| n.layer.transition.as_ref().and_then(|t| t.tid.clone()))
            .collect();
        let baked: rustc_hash::FxHashMap<LayerId, (TextureRef, i16, u64)> = self
            .baked_images
            .borrow()
            .iter()
            .map(|(id, (tex, alpha, seq))| (id.clone(), (tex.clone(), *alpha, *seq)))
            .collect();
        let mut log = std::mem::take(&mut self.image_log);
        let before = log.len();
        log.retain(|op| {
            let target = op.target.as_ref().unwrap_or(&op.source);

            let Some(node) = self.nodes.get(target) else {
                return true;
            };
            if protected.contains(target) {
                return true;
            }
            !baked.get(target).is_some_and(|(tex, alpha, seq)| {
                *tex == node.layer.texture && *alpha == node.layer.alpha && op.seq <= *seq
            })
        });
        self.image_log = log;
        if self.image_log.len() != before {
            self.rebuild_log_indices();
        }
    }

    pub fn commit_baked(&self, failed_targets: &[Vec<u8>]) {
        let pending = std::mem::take(&mut *self.pending_baked.borrow_mut());
        let pending_copies = std::mem::take(&mut *self.pending_copies.borrow_mut());
        if pending.is_empty() && pending_copies.is_empty() {
            return;
        }
        let failed: BTreeSet<&[u8]> = failed_targets.iter().map(Vec::as_slice).collect();
        {
            let mut baked = self.baked_images.borrow_mut();
            for (target, entry) in pending {
                if failed.contains(target.as_bytes()) {
                    continue;
                }
                baked.insert(target, entry);
            }
        }
        {
            let mut baked = self.baked_copies.borrow_mut();
            for (id, dest) in pending_copies {
                if failed.contains(dest.as_bytes()) {
                    continue;
                }
                baked.insert(id);
            }
        }
    }

    pub fn discard_baked(&self) {
        self.pending_baked.borrow_mut().clear();
        self.pending_copies.borrow_mut().clear();
    }
}
