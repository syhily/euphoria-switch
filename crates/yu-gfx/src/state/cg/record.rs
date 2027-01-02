use std::rc::Rc;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::Layer;
use crate::layer::LayerId;
use crate::layer::TextureRef;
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
        let mask_path = path::normalize(mask_raw, None, false).path;
        let Some(target_node) = self.tree.nodes.get(target) else {
            return;
        };
        let target_is_group = target_node.layer.is_group();
        let target_size = target_node.layer.image_size();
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
        let mask_texture = self
            .tree
            .nodes
            .get(&mask_path)
            .map(|n| n.layer.texture.clone())
            .filter(|t| {
                matches!(
                    t,
                    TextureRef::Asset(_)
                        | TextureRef::Snapshot(_)
                        | TextureRef::SolidBlack1x1
                        | TextureRef::Movie { .. }
                )
            });
        self.tree.next_texture_seq();
        let mask_size = self.tree.layer(&mask_path).and_then(Layer::image_size);
        let mask = self.layer_surface(&mask_path);
        let mismatch = target_size.zip(mask_size).is_some_and(|(t, m)| t != m)
            || mask
                .as_ref()
                .is_some_and(|m| self.layer_surface(target).is_some_and(|t| t.canvas() != m.canvas()));
        if mismatch
            || mask
                .as_ref()
                .is_some_and(|m| self.update_surface(target, Some(true), SurfaceEdit::Mask(&mask_path, m)))
        {
            let node = self.tree.nodes.get_mut(target).expect("mask target");
            Rc::make_mut(&mut node.layer).mask = None;
            if mismatch {
                self.push_diag(
                    "CG",
                    error::recoverable(
                        error::code::MASK_UNSUPPORTED,
                        "MID not composited (gfx.mask.size.mismatch); the base image keeps drawing",
                    ),
                );
            } else {
                self.text.glyph_chains.remove(target);
            }
            return;
        }
        let status = if mask_texture.is_some() {
            OpStatus::Executable
        } else {
            OpStatus::Unimplemented("gfx.mask.source.unsupported")
        };
        if let OpStatus::Unimplemented(reason) = status {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::MASK_UNSUPPORTED,
                    format!("MID not composited ({reason}); the base image keeps drawing"),
                ),
            );
        } else {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::MASK_UNSUPPORTED,
                    "MID pixels could not be composited at command time (source or target has no pixels yet); the base image keeps drawing",
                ),
            );
        }
    }
}
