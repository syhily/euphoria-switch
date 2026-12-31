use crate::layer::LayerId;
use crate::op::ImageOp;
use crate::op::OpStatus;
use crate::state::GfxState;

fn touches(op: &ImageOp) -> [Option<LayerId>; 4] {
    [
        Some(op.source.clone()),
        op.source2.clone(),
        op.source3.clone(),
        Some(op.target.clone().unwrap_or_else(|| op.source.clone())),
    ]
}

fn overlaps(a: &[Option<LayerId>; 4], b: &[Option<LayerId>; 4]) -> bool {
    a.iter().flatten().any(|x| b.iter().flatten().any(|y| x == y))
}

impl GfxState {
    pub(crate) fn retry_deferred_image_ops(&mut self) {
        let mut blocked: Vec<[Option<LayerId>; 4]> = Vec::new();
        let mut index = 0;
        while index < self.image_log.len() {
            let op = self.image_log[index].clone();
            let layers = touches(&op);
            let retryable = op.status == OpStatus::Executable
                && !self.retried_image_ops.contains(&op.seq)
                && self.nodes.contains_key(&op.source)
                && op.target.as_ref().is_none_or(|t| self.nodes.contains_key(t))
                && self.layer_surface(&op.source).is_some();
            if !retryable || blocked.iter().any(|earlier| overlaps(earlier, &layers)) {
                blocked.push(layers);
                index += 1;
                continue;
            }

            let mut later: Vec<ImageOp> = Vec::new();
            let mut position = index + 1;
            while position < self.image_log.len() {
                if overlaps(&layers, &touches(&self.image_log[position])) {
                    let deferred = self.image_log.remove(position);
                    self.index_forget_image(&deferred);
                    later.push(deferred);
                } else {
                    position += 1;
                }
            }
            self.image_log.remove(index);
            self.index_forget_image(&op);
            let max_seq = self.image_log.iter().map(|op| op.seq).max().unwrap_or(0);
            self.cgact_image(crate::op::ImageOpInput {
                name: "CGACT",
                action: op.action,
                source: op.source,
                target: op.target,
                set: op.set,
                set2: op.set2,
                set_str: op.set_str,
                sx: op.sx,
                sy: op.sy,
                x: op.x,
                y: op.y,
                x2: op.x2,
                y2: op.y2,
                region_from_fixed: op.region_from_fixed,
            });
            let requeued = self.image_log.last().is_some_and(|op| op.seq > max_seq);
            for requeued in self.image_log.iter().filter(|op| op.seq > max_seq) {
                self.retried_image_ops.insert(requeued.seq);
            }
            if requeued {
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
}
