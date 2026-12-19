use crate::op::CopySource;
use crate::op::ImageAction;
use crate::op::ImageOp;
use crate::state::GfxState;

impl GfxState {
    pub(crate) fn supersede_image_op(&mut self, op: &ImageOp) {
        let anchored_transition = op.action == ImageAction::Other("transition") && (op.x.is_some() || op.y.is_some());
        let full_cover = self.transition_covers_target(op);
        let pure_write = op.action.is_scale()
            || matches!(
                op.action,
                ImageAction::Horizontal | ImageAction::Vertical | ImageAction::Other("mask_alpha")
            )
            || (op.action == ImageAction::Other("transition") && (!anchored_transition || full_cover))
            || (op.action == ImageAction::Other("transition2") && full_cover);
        if !pure_write {
            return;
        }

        let target = op.target.as_ref().unwrap_or(&op.source);

        let is_transition_family = matches!(op.action, ImageAction::Other("transition" | "transition2"));
        if target == &op.source && !is_transition_family {
            return;
        }

        let is_scale = op.action.is_scale();
        let Some(pos) = self.image_log.iter().rposition(|old| {
            old.action == op.action
                && old.target.as_ref().unwrap_or(&old.source) == target
                && (is_scale || old.source == op.source)
        }) else {
            return;
        };
        let later_seq = self.image_log[pos].seq;

        let read_later = self.image_log.iter().skip(pos + 1).any(|later| {
            let reads_target = &later.source == target
                || later.source2.as_ref() == Some(target)
                || later.source3.as_ref() == Some(target);
            if !reads_target {
                return false;
            }

            if is_transition_family && later.target.as_ref() == Some(target) {
                return false;
            }

            if is_transition_family && later.action.is_scale() {
                return false;
            }
            true
        }) || self
            .copy_log
            .iter()
            .any(|copy| copy.seq > later_seq && matches!(&copy.source, CopySource::Layer(id) if id == target));
        if read_later {
            return;
        }
        let removed = self.image_log.remove(pos);
        self.index_forget_image(&removed);
        self.baked_images.borrow_mut().remove(target);
    }

    pub(crate) fn supersede_full_paint(&mut self, op: &ImageOp) {
        if !matches!(
            op.action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        ) {
            return;
        }
        if op.x.is_some() || op.y.is_some() || op.x2.is_some() || op.y2.is_some() {
            return;
        }

        let target = op.target.as_ref().unwrap_or(&op.source);

        let repeated_full_paint = matches!(op.action, ImageAction::RectPaint3)
            && self.image_log.iter().any(|old| {
                old.action == op.action
                    && old.source == op.source
                    && old.target == op.target
                    && old.set == op.set
                    && old.set2 == op.set2
                    && old.set_str == op.set_str
                    && old.sx == op.sx
                    && old.sy == op.sy
            });
        if repeated_full_paint {
            let paint_seq = op.seq;
            let mut read_seqs: Vec<u64> = self
                .image_log
                .iter()
                .filter(|old| &old.source == target)
                .map(|old| old.seq)
                .chain(
                    self.copy_log
                        .iter()
                        .filter(|copy| matches!(&copy.source, CopySource::Layer(id) if id == target))
                        .map(|copy| copy.seq),
                )
                .collect();
            read_seqs.sort_unstable();
            let mut dropped = 0usize;
            self.image_log.retain(|old| {
                let old_target = old.target.as_ref().unwrap_or(&old.source);
                if old_target != target || old.seq >= paint_seq {
                    return true;
                }

                let after = read_seqs.partition_point(|seq| *seq <= old.seq);
                if read_seqs.get(after).is_some_and(|seq| *seq < paint_seq) {
                    true
                } else {
                    dropped += 1;
                    false
                }
            });
            if dropped > 0 {
                self.image_log_dropped += dropped as u64;
                self.rebuild_log_indices();
            }
        }
        let same = |old: &ImageOp| {
            old.action == op.action
                && old.source == op.source
                && old.target == op.target
                && old.set == op.set
                && old.set2 == op.set2
                && old.set_str == op.set_str
                && old.sx == op.sx
                && old.sy == op.sy
        };

        let last_read = self
            .image_log
            .iter()
            .filter(|old| &old.source == target)
            .map(|old| old.seq)
            .chain(
                self.copy_log
                    .iter()
                    .filter(|copy| matches!(&copy.source, CopySource::Layer(id) if id == target))
                    .map(|copy| copy.seq),
            )
            .max();
        let before = self.image_log.len();
        match last_read {
            Some(cutoff) => {
                let keep = self
                    .image_log
                    .iter()
                    .filter(|old| same(old) && old.seq <= cutoff)
                    .map(|old| old.seq)
                    .max();
                let keep_seq = keep;
                self.image_log.retain(|old| {
                    if !same(old) {
                        return true;
                    }
                    match keep_seq {
                        Some(seq) => old.seq == seq,
                        None => false,
                    }
                });
            }
            None => self.image_log.retain(|old| !same(old)),
        }
        if self.image_log.len() != before {
            self.rebuild_log_indices();
        }
        self.baked_images.borrow_mut().remove(target);
    }
}
