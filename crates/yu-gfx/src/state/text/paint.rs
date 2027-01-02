use crate::error;
use crate::layer::LayerId;
use crate::state::GfxState;
use crate::state::PixelPaint;
use crate::state::cg::SurfaceEdit;
use crate::text::MAX_TEXT_DRAWS_PER_LAYER;
use crate::text::TextDraw;

impl GfxState {
    pub(crate) fn bump_text_draws(&mut self) {
        self.text.text_draws_rev = self.text.text_draws_rev.wrapping_add(1);
    }

    pub(crate) fn paint_command_text(&mut self, target: &LayerId, draw: &TextDraw) -> bool {
        if self.text.text_surface.layer.as_ref() == Some(target) && !self.text.text_surface.glyphs.is_empty() {
            return false;
        }
        if self.surface_sink_supports(&crate::surface::command::SurfaceOp::Text(draw.clone())) {
            let noop: crate::state::TextPaint = Box::new(|_, _, _| {});
            if self.draw_text_pixels(target, Some(draw), &noop) && self.surfaces.surface_edit_on_gpu.get() {
                return true;
            }
        }
        let Some(paint) = self
            .text
            .text_rasterizer
            .borrow_mut()
            .as_mut()
            .and_then(|rasterize| rasterize(crate::state::TextPaintRequest::Draw(draw)))
        else {
            return false;
        };
        self.draw_text_pixels(target, Some(draw), paint.as_ref())
    }

    pub(crate) fn draw_pixels(&mut self, target: &LayerId, paint: &PixelPaint<'_>) -> bool {
        self.draw_text_pixels(target, None, paint)
    }

    pub(crate) fn draw_text_pixels(
        &mut self,
        target: &LayerId,
        text: Option<&TextDraw>,
        paint: &PixelPaint<'_>,
    ) -> bool {
        let edit = match text {
            Some(draw) => SurfaceEdit::Text(draw, paint),
            None => SurfaceEdit::Draw(paint),
        };
        if !self.update_surface(target, None, edit) {
            return false;
        }
        self.text.glyph_chains.remove(target);
        self.next_texture_seq();
        true
    }

    pub fn push_text_draw(&mut self, target: &LayerId, draw: TextDraw) {
        let (dropped, changed) = {
            let texts = self.text.text_draws.entry(target.clone()).or_default();
            let before = texts.dropped;
            let changed = texts.push(draw);
            (texts.dropped - before, changed)
        };
        if changed {
            self.text.text_revision_seq = self.text.text_revision_seq.wrapping_add(1);
            let seq = self.text.text_revision_seq;
            if let Some(texts) = self.text.text_draws.get_mut(target) {
                texts.revision = seq;
            }
            self.bump_text_draws();
        }
        if dropped > 0 {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::TEXT_UNSUPPORTED,
                    format!(
                        "text draws for one layer hit the {MAX_TEXT_DRAWS_PER_LAYER} cap; dropped the oldest {dropped}",
                    ),
                ),
            );
        }
    }
}
