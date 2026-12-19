use crate::error;
use crate::layer::LayerId;
use crate::state::GfxState;
use crate::state::text::TextSurface;

impl GfxState {
    pub fn clear_text_pending(&mut self) {
        if self.text_pending.is_none() {
            return;
        }
        self.invalidate_frame();
        self.text_pending = None;
    }

    pub fn clear_text(&mut self) {
        self.invalidate_frame();
        self.text_pending = None;
        let rev = self.text_surface.rev.wrapping_add(1);
        self.text_surface = TextSurface {
            rev,
            ..TextSurface::default()
        };
        self.current_text = LayerId::new(Vec::new());
    }

    pub fn clear_layer_texts(&mut self, id: &LayerId) {
        if self.text_surface.layer.as_ref() == Some(id) {
            self.text_surface.glyphs.clear();
            self.text_surface.rev = self.text_surface.rev.wrapping_add(1);
        }
        let Some((draws, images)) = self.text_draws.get(id).map(|texts| {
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
        self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
        let seq = self.text_revision_seq;
        if let Some(texts) = self.text_draws.get_mut(id) {
            texts.draws.clear();
            texts.seen.clear();
            texts.dropped = 0;
            texts.revision = seq;
        }
        self.bump_text_draws();
    }
}
