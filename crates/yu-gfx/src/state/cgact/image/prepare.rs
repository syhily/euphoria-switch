use std::rc::Rc;

use crate::error;
use crate::layer::EngineValue;
use crate::layer::LayerId;
use crate::layer::TextureRef;
use crate::op::ImageAction;
use crate::op::ImageOpInput;
use crate::state::GfxState;
use crate::state::cg::SurfaceEdit;
use crate::state::text::GlyphChainOffsets;

impl GfxState {
    pub(crate) fn prepare_cgact_image_target(&mut self, input: &ImageOpInput<'_>) -> Option<()> {
        let action = &input.action;
        let source = &input.source;
        let target = &input.target;
        let set = &input.set;
        let set2 = &input.set2;
        let set_str = &input.set_str;
        let (sx, sy, x, y, x2, y2) = (input.sx, input.sy, input.x, input.y, input.x2, input.y2);
        let target = target.clone();
        if !self.tree.nodes.contains_key(source) && !self.tree.nodes.contains_key(source) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!("image-op source `{}` does not exist", source.display()),
                ),
            );
            return None;
        }
        let explicit_target = target.is_some();
        let target = target.or_else(|| Some(source.clone()));
        if let Some(t) = &target {
            if !self.tree.nodes.contains_key(t) {
                let size = matches!(
                    action,
                    ImageAction::RectPaint2 | ImageAction::Reverse | ImageAction::Horizontal | ImageAction::Vertical
                )
                .then(|| self.layer_surface_size(source))
                .flatten();
                if !self.create_cgact_target(t, TextureRef::SolidBlack1x1, size) {
                    return None;
                }
            }
            if self.tree.nodes.get(t).is_some_and(|n| n.layer.is_group()) {
                self.push_diag(
                    "CGACT",
                    error::unimplemented(
                        error::code::IMAGEOP_UNSUPPORTED,
                        "image-op target is a layer group: write-to-composite-texture semantics are not evidenced",
                    ),
                );
                return None;
            }
        }
        if action.is_meido()
            && !explicit_target
            && [sx, sy, x, y, x2, y2].iter().all(Option::is_none)
            && set2.is_none()
            && set_str.is_none()
            && !self.text.glyph_chains.contains_key(source)
            && self.tree.layer(source).is_some_and(|layer| match &layer.texture {
                TextureRef::Asset(_) => true,
                TextureRef::Snapshot(id) => self.surfaces.frozen_surface(*id).is_some_and(|surface| match surface {
                    crate::FrozenSurface::Fill(_) => true,
                    crate::FrozenSurface::Asset(_) => surface.source_file().is_some(),
                }),
                _ => false,
            })
            && let Some(gain) = set.as_ref().and_then(EngineValue::as_int)
            && self.update_surface(source, None, SurfaceEdit::Meido(gain))
        {
            self.tree.next_texture_seq();
            return None;
        }
        if self.lower_glyph_chain(
            action,
            source,
            target.as_ref(),
            explicit_target,
            set.as_ref(),
            GlyphChainOffsets { sx, sy, x, y },
        ) {
            return None;
        }
        Some(())
    }
}
impl GfxState {
    pub(crate) fn try_fast_rotation(&mut self, input: &ImageOpInput<'_>, target: &Option<LayerId>) -> Option<()> {
        let action = &input.action;
        let set = &input.set;
        let set2 = &input.set2;
        let set_str = &input.set_str;
        let source = &input.source;
        let (sx, sy, x, x2, y, y2) = (input.sx, input.sy, input.x, input.x2, input.y, input.y2);
        if *action == ImageAction::Rotation
            && [sx, sy, x, y, x2, y2].iter().all(Option::is_none)
            && set2.is_none()
            && set_str.is_none()
            && !self.text.glyph_chains.contains_key(source)
            && let Some(degrees) = set.as_ref().and_then(EngineValue::as_int)
            && let Some(target_key) = target.as_ref()
        {
            let reuse = target_key != source;
            if self.update_surface(target_key, None, SurfaceEdit::Rotation(source, degrees, reuse)) {
                if let Some(node) = self.tree.nodes.get_mut(target_key) {
                    Rc::make_mut(&mut node.layer).alpha_aware = degrees % 180 != 0;
                }
                self.tree.next_texture_seq();
                return None;
            }
        }
        Some(())
    }
}
