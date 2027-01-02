use crate::error;
use crate::layer::LayerId;
use crate::state::GfxState;

impl GfxState {
    pub fn clear_text_pending(&mut self) {
        if self.text.text_pending.is_none() {
            return;
        }
        self.windows_state.invalidate_frame();
        self.text.text_pending = None;
    }

    pub fn clear_layer_texts(&mut self, id: &LayerId) {
        if self.text.text_surface.layer.as_ref() == Some(id) {
            self.text.text_surface.glyphs.clear();
            self.text.text_surface.rev = self.text.text_surface.rev.wrapping_add(1);
        }
        let Some((draws, images)) = self.text.text_draws.get(id).map(|texts| {
            (
                texts.draws.len(),
                texts.draws.iter().filter(|draw| draw.image.is_some()).count(),
            )
        }) else {
            return;
        };
        if draws == 0 {
            return;
        }
        if images > 0 {
            self.push_diag(
                "CGACT",
                error::verbose(
                    error::code::TEXT_IMAGE_GLYPH,
                    format!(
                        "clearing text layer {}: dropped {} image glyphs (of {} total)",
                        id.display(),
                        images,
                        draws
                    ),
                ),
            );
        }
        self.text.text_revision_seq = self.text.text_revision_seq.wrapping_add(1);
        let seq = self.text.text_revision_seq;
        if let Some(texts) = self.text.text_draws.get_mut(id) {
            texts.draws.clear();
            texts.seen.clear();
            texts.dropped = 0;
            texts.revision = seq;
        }
        self.text.bump_text_draws();
    }
}
