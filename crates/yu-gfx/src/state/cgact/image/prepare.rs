use super::EngineValue;
use super::GfxState;
use super::ImageAction;
use super::LayerId;
use super::SurfaceEdit;
use super::TextureRef;
use super::error;
impl GfxState {
    pub(crate) fn prepare_cgact_image_target(
        &mut self,
        action: &ImageAction,
        source: &LayerId,
        target: &Option<LayerId>,
        set: &Option<EngineValue>,
        set2: &Option<EngineValue>,
        set_str: &Option<Vec<u8>>,
        sx: Option<f64>,
        sy: Option<f64>,
        x: Option<f64>,
        y: Option<f64>,
        x2: Option<f64>,
        y2: Option<f64>,
    ) -> Option<()> {
        let target = target.clone();
        if !self.nodes.contains_key(source) {
            if !self.nodes.contains_key(source) {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("image-op source `{}` does not exist", source.display()),
                    ),
                );
                return None;
            }
        }
        let explicit_target = target.is_some();
        let target = target.or_else(|| Some(source.clone()));
        if let Some(t) = &target {
            if !self.nodes.contains_key(t) {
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
            if self.nodes.get(t).is_some_and(|n| n.layer.is_group()) {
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
            && !self.glyph_chains.contains_key(source)
            && self.layer(source).is_some_and(|layer| match &layer.texture {
                TextureRef::Asset(_) => true,
                TextureRef::Snapshot(id) => self.frozen_surface(*id).is_some_and(|surface| match surface {
                    crate::FrozenSurface::Fill(_) => true,
                    crate::FrozenSurface::Asset(_) => surface.source_file().is_some(),
                }),
                _ => false,
            })
        {
            if let Some(gain) = set.as_ref().and_then(EngineValue::as_int) {
                if self.update_surface(source, None, SurfaceEdit::Meido(gain)) {
                    self.next_texture_seq();
                    return None;
                }
            }
        }
        if self.lower_glyph_chain(
            &action,
            source,
            target.as_ref(),
            explicit_target,
            set.as_ref(),
            sx,
            sy,
            x,
            y,
        ) {
            return None;
        }
        Some(())
    }
}
