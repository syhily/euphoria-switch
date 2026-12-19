use std::sync::Arc;

use crate::error;
use crate::layer::CopyId;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::LayerKind;
use crate::layer::LayerStatus;
use crate::layer::TextureRef;
use crate::op::CopyKind;
use crate::op::CopyOp;
use crate::op::ImageAction;
use crate::op::ImageOp;
use crate::op::OpStatus;
use crate::state::GfxState;
use crate::state::copy_attributes;
impl GfxState {
    pub(crate) fn copy_target_is_clear(&self, dest: &LayerId) -> bool {
        if self
            .layer_fill(dest)
            .is_some_and(|fill| fill.rgba == [0; 4] && (fill.covered == fill.canvas || fill.padding == [0; 4]))
        {
            return true;
        }
        let Some(node) = self.nodes.get(dest) else {
            return false;
        };
        if self.text_draws.get(dest).is_some_and(|texts| !texts.draws.is_empty())
            || (self.text_surface.layer.as_ref() == Some(dest) && !self.text_surface.glyphs.is_empty())
        {
            return false;
        }
        let Some(clear) = self
            .image_log
            .iter()
            .rev()
            .find(|op| op.target.as_ref().unwrap_or(&op.source) == dest)
        else {
            return false;
        };
        clear.status == OpStatus::Executable
            && clear.action == ImageAction::RectPaint3
            && clear
                .target_base
                .as_ref()
                .is_some_and(|base| base.texture == node.layer.texture)
            && !clear.region_from_fixed
            && clear.x.is_none()
            && clear.y.is_none()
            && clear.x2.is_none()
            && clear.y2.is_none()
            && clear.set.as_ref().and_then(EngineValue::as_int) == Some(0)
            && !self
                .copy_log
                .iter()
                .rev()
                .take_while(|copy| copy.seq > clear.seq)
                .any(|copy| &copy.dest == dest && copy.status == OpStatus::Executable)
    }

    pub fn prune_rebound_image_ops(&mut self, dest: &LayerId, file_reset: bool) -> rustc_hash::FxHashSet<CopyId> {
        let mut released = rustc_hash::FxHashSet::default();

        if !file_reset && !self.image_target_counts.contains_key(dest) {
            return released;
        }
        if file_reset {
            let mut dropped: Vec<ImageOp> = Vec::new();
            self.image_log.retain(|op| {
                let target = op.target.as_ref().unwrap_or(&op.source);
                let snapshot = match op.source_texture {
                    Some(TextureRef::Snapshot(id)) => Some(id),
                    _ => None,
                };
                if &op.source != target && target == dest {
                    released.extend(snapshot);
                    dropped.push(op.clone());
                    return false;
                }

                let immutable_source = matches!(
                    op.source_texture,
                    Some(TextureRef::Snapshot(_) | TextureRef::Asset(_) | TextureRef::Movie { .. })
                );
                let keep = &op.source != dest || target == dest || immutable_source;
                if !keep {
                    dropped.push(op.clone());
                }
                keep
            });
            for op in &dropped {
                self.index_forget_image(op);
            }
        }

        let reads = self.snapshot_readers();
        let mut dropped: Vec<ImageOp> = Vec::new();
        self.image_log.retain(|op| {
            let target = op.target.as_ref().unwrap_or(&op.source);
            let base = op.target_base.as_ref().map(|base| &base.texture);
            if target != dest {
                let Some(TextureRef::Snapshot(id)) = base else {
                    return true;
                };
                if target != &op.source || reads.contains_key(id) {
                    return true;
                }
                let keep = self
                    .nodes
                    .get(target)
                    .is_some_and(|node| node.layer.texture == TextureRef::Snapshot(*id));
                if !keep {
                    dropped.push(op.clone());
                }
                return keep;
            }
            let keep = matches!(base, Some(TextureRef::Snapshot(id))
                if reads.get(id).is_some_and(|&read| op.seq < read));
            if !keep {
                dropped.push(op.clone());
            }
            keep
        });
        for op in &dropped {
            self.index_forget_image(op);
        }

        released.retain(|id| !reads.contains_key(id));
        released
    }

    pub(crate) fn bind_copy(
        &mut self,
        kind: CopyKind,
        source: &LayerId,
        dest: &LayerId,
        copy_id: CopyId,
        status: OpStatus,
    ) {
        if kind == CopyKind::Copy && source != dest {
            let attrs = Arc::clone(&self.nodes[source].layer);
            if let Some(node) = self.nodes.get_mut(dest) {
                copy_attributes(&attrs, Arc::make_mut(&mut node.layer));
            }
        }
        if status == OpStatus::Executable && dest != source {
            self.clear_layer_texts(dest);
        }

        let copied_flag = (!matches!(kind, CopyKind::TexCopy | CopyKind::TexSsCopy))
            .then(|| self.nodes.get(source).is_some_and(|n| n.layer.alpha_aware));
        if let Some(node) = self.nodes.get_mut(dest) {
            let layer = Arc::make_mut(&mut node.layer);
            layer.texture = TextureRef::Snapshot(copy_id);
            if let Some(flag) = copied_flag {
                layer.alpha_aware = flag;
            }

            layer.kind = LayerKind::Image { size: None };
            layer.display_rect = Some(copy_id);
            layer.fill = None;
            layer.set_texture_status(match status {
                OpStatus::Executable => LayerStatus::Executable,
                OpStatus::Unimplemented(why) => LayerStatus::Unimplemented(why),
            });
        }
        self.invalidate_order(dest);
        if status != OpStatus::Executable {
            let why = match status {
                OpStatus::Unimplemented(why) => why,
                OpStatus::Executable => unreachable!(),
            };
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    format!("{} not executed: {why}", kind.name()),
                ),
            );
        }
    }

    pub fn lookup_copy(&self, id: CopyId) -> Option<&CopyOp> {
        let index = self.copy_log.binary_search_by_key(&id, |c| c.id).ok()?;
        self.copy_log.get(index)
    }
}
