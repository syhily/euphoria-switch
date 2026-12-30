use std::rc::Rc;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::op::CopyOp;
use crate::op::ImageOp;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::node::MAX_OP_LOG;
use crate::state::node::decrement_layer_count;
use crate::state::paint_flag;
use crate::state::region_covers_whole;

impl GfxState {
    pub(crate) fn push_copy_log(&mut self, op: CopyOp) {
        if self.copy_log.len() >= MAX_OP_LOG {
            let drop = self.copy_log.len() / 2;
            self.copy_log.drain(..drop);
            self.copy_log_dropped += drop as u64;
            self.rebuild_log_indices();
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::LOG_TRUNCATED,
                    format!("the copy log hit the {MAX_OP_LOG} cap; the oldest entry was dropped"),
                ),
            );
        }
        self.index_note_copy(&op);
        self.copy_log.push(op);
    }

    pub fn push_image_log(&mut self, op: ImageOp) {
        let whole_layer = region_covers_whole(
            op.target
                .as_ref()
                .or(Some(&op.source))
                .and_then(|id| self.nodes.get(id))
                .and_then(|n| n.layer.image_size()),
            op.x,
            op.y,
            op.x2,
            op.y2,
        );
        let flag_effect = paint_flag(&op.action, op.set.as_ref(), whole_layer)
            .or_else(|| (op.status == OpStatus::Executable && op.action.is_layer_composite()).then_some(true));
        if op.status == OpStatus::Executable
            && let Some(value) = flag_effect
            && let Some(node) = self.nodes.get_mut(op.target.as_ref().unwrap_or(&op.source))
        {
            Rc::make_mut(&mut node.layer).alpha_aware = value;
        }
        self.supersede_image_op(&op);
        self.supersede_full_paint(&op);
        if self.image_log.len() >= MAX_OP_LOG {
            let drop = self.image_log.len() / 2;
            let dropped: Vec<LayerId> = self.image_log[..drop]
                .iter()
                .map(|op| op.target.clone().unwrap_or_else(|| op.source.clone()))
                .collect();
            self.image_log.drain(..drop);
            self.baked_images.borrow_mut().clear();
            self.rebuild_log_indices();
            for target in dropped {
                self.mark_pixel_history_lost(&target);
            }
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::LOG_TRUNCATED,
                    format!("the image log hit the {MAX_OP_LOG} cap; the oldest entry was dropped"),
                ),
            );
        }
        self.index_note_image(&op);
        self.image_log.push(op);
    }

    pub(crate) fn index_note_copy(&mut self, op: &CopyOp) {
        if op.status == OpStatus::Executable {
            self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        *self.copy_dest_counts.entry(op.dest.clone()).or_insert(0) += 1;
        self.note_pixel_seq(&op.dest, op.seq);
    }

    pub(crate) fn index_note_image(&mut self, op: &ImageOp) {
        if op.status == OpStatus::Executable {
            self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        *self.image_source_counts.entry(op.source.clone()).or_insert(0) += 1;
        *self.image_target_counts.entry(target.clone()).or_insert(0) += 1;
        for extra in [&op.source2, &op.source3].into_iter().flatten() {
            *self.image_source2_3_counts.entry(extra.clone()).or_insert(0) += 1;
        }
        self.note_pixel_seq(target, op.seq);
        let tail = self.layer_tail.entry(target.clone()).or_default();
        if op.status != OpStatus::Executable || !op.action.is_meido() || target != &op.source {
            tail.last_non_meido_seq = op.seq;
        } else {
            tail.last_meido = Some((
                op.seq,
                op.set
                    .as_ref()
                    .and_then(EngineValue::as_int)
                    .map(|v| (v as u32) & 0x00ff_ffff),
            ));
        }
    }

    pub(crate) fn index_forget_copy(&mut self, op: &CopyOp) {
        if op.status == OpStatus::Executable {
            self.forget_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        decrement_layer_count(&mut self.copy_dest_counts, &op.dest);
    }

    pub(crate) fn index_forget_image(&mut self, op: &ImageOp) {
        if op.status == OpStatus::Executable {
            self.forget_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        decrement_layer_count(&mut self.image_target_counts, target);
        decrement_layer_count(&mut self.image_source_counts, &op.source);
        for extra in [&op.source2, &op.source3].into_iter().flatten() {
            decrement_layer_count(&mut self.image_source2_3_counts, extra);
        }

        if let Some(tail) = self.layer_tail.get_mut(target) {
            if tail.last_meido.is_some_and(|(seq, _)| seq == op.seq) {
                tail.last_meido = None;
                tail.last_non_meido_seq = tail.last_non_meido_seq.max(op.seq);
            } else if op.action.is_meido() && target == &op.source {
                tail.last_non_meido_seq = tail.last_non_meido_seq.max(op.seq);
            }
        }
    }

    pub(crate) fn note_snapshot_read(&mut self, source_texture: Option<&TextureRef>, seq: u64) {
        let Some(TextureRef::Snapshot(id)) = source_texture else {
            return;
        };
        let seqs = self.snapshot_reads.entry(*id).or_default();

        match seqs.last_mut() {
            Some((last, count)) if *last == seq => *count += 1,
            Some((last, _)) if *last < seq => seqs.push((seq, 1)),
            Some(_) => {
                let index = seqs.partition_point(|(value, _)| *value < seq);
                match seqs.get_mut(index) {
                    Some((value, count)) if *value == seq => *count += 1,
                    _ => seqs.insert(index, (seq, 1)),
                }
            }
            None => seqs.push((seq, 1)),
        }
    }

    pub(crate) fn forget_snapshot_read(&mut self, source_texture: Option<&TextureRef>, seq: u64) {
        let Some(TextureRef::Snapshot(id)) = source_texture else {
            return;
        };
        let Some(seqs) = self.snapshot_reads.get_mut(id) else {
            return;
        };
        let index = seqs.partition_point(|(value, _)| *value < seq);
        let Some((value, count)) = seqs.get_mut(index) else {
            return;
        };
        if *value != seq {
            return;
        }
        *count -= 1;
        if *count == 0 {
            seqs.remove(index);
        }
        if seqs.is_empty() {
            self.snapshot_reads.remove(id);
        }
    }

    pub(crate) fn rebuild_log_indices(&mut self) {
        let image_log = std::mem::take(&mut self.image_log);
        let copy_log = std::mem::take(&mut self.copy_log);
        self.pixel_last_seq.clear();
        self.snapshot_reads.clear();
        self.image_target_counts.clear();
        self.copy_dest_counts.clear();
        self.layer_tail.clear();
        self.image_source_counts.clear();
        self.image_source2_3_counts.clear();
        for op in &image_log {
            self.index_note_image(op);
        }
        for op in &copy_log {
            if op.status == OpStatus::Executable {
                self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
            }
            *self.copy_dest_counts.entry(op.dest.clone()).or_insert(0) += 1;
        }
        self.image_log = image_log;
        self.copy_log = copy_log;
    }
}
