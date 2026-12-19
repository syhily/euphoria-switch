use std::sync::Arc;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::op::ImageAction;
use crate::op::ImageOp;
use crate::op::OpStatus;
use crate::path;
use crate::state::GfxState;
use crate::state::cg::SurfaceEdit;
use crate::state::query::find_str;
impl GfxState {
    pub(crate) fn record_mask_op(&mut self, target: &LayerId, params: &[(std::rc::Rc<str>, EngineValue, bool)]) {
        let Some(mask_raw) = find_str(params, "MID") else {
            return;
        };
        if mask_raw.is_empty() {
            return;
        }
        let mask_path = path::normalize(&mask_raw, None, false).path;
        let Some(target_node) = self.nodes.get(target) else {
            return;
        };
        let target_is_group = target_node.layer.is_group();
        let target_size = target_node.layer.image_size();
        let target_alpha = target_node.layer.alpha;
        if target_is_group {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::MASK_UNSUPPORTED,
                    "layer-group MID: the composite surface alpha write path is not implemented; the base image keeps drawing",
                ),
            );
            return;
        }
        let mask_texture = self.nodes.get(&mask_path).map(|n| n.layer.texture.clone()).filter(|t| {
            matches!(
                t,
                TextureRef::Asset(_) | TextureRef::Snapshot(_) | TextureRef::SolidBlack1x1 | TextureRef::Movie { .. }
            )
        });
        let seq = self.next_texture_seq();
        let mask_size = self.layer(&mask_path).and_then(Layer::image_size);
        let mask = self.layer_surface(&mask_path);
        let mismatch = target_size.zip(mask_size).is_some_and(|(t, m)| t != m)
            || mask
                .as_ref()
                .is_some_and(|m| self.layer_surface(target).is_some_and(|t| t.canvas() != m.canvas()));
        if mismatch
            || mask
                .as_ref()
                .is_some_and(|m| self.update_surface(target, Some(true), SurfaceEdit::Mask(m)))
        {
            let node = self.nodes.get_mut(target).expect("mask target");
            Arc::make_mut(&mut node.layer).mask = None;
            if mismatch {
                self.push_diag(
                    "CG",
                    error::recoverable(
                        error::code::MASK_UNSUPPORTED,
                        "MID not composited (gfx.mask.size.mismatch); the base image keeps drawing",
                    ),
                );
            } else {
                self.glyph_chains.remove(target);
            }
            return;
        }
        let status = if mask_texture.is_some() {
            OpStatus::Executable
        } else {
            OpStatus::Unimplemented("gfx.mask.source.unsupported")
        };
        let source_alpha = self.nodes.get(&mask_path).map(|n| n.layer.alpha).unwrap_or(256);

        let target_base = self.image_target_base(&target);
        let snapshot_texts = self.source_text_snapshot(&mask_path);

        self.push_image_log(ImageOp {
            seq,
            source: mask_path.clone(),
            source2: None,
            source3: None,
            source_texture: mask_texture,
            target_base,
            target: Some(target.clone()),
            texts: if mask_path == *target {
                Vec::new()
            } else {
                snapshot_texts.0
            },
            texts_signature: if mask_path == *target { 0 } else { snapshot_texts.1 },
            action: ImageAction::Other("mask_alpha"),
            set: None,
            set2: None,
            set_str: None,
            sx: None,
            sy: None,
            x: None,
            y: None,
            x2: None,
            y2: None,
            region_from_fixed: false,
            alpha_aware: false,
            source_alpha,
            target_alpha,
            resize_base: None,
            status,
        });
        if status == OpStatus::Executable {
            if let Some(node) = self.nodes.get_mut(target) {
                Arc::make_mut(&mut node.layer).alpha_aware = true;
            }
        } else if let OpStatus::Unimplemented(reason) = status {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::MASK_UNSUPPORTED,
                    format!("MID not composited ({reason}); the base image keeps drawing"),
                ),
            );
        }
    }
}
