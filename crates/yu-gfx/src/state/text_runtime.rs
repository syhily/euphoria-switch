use std::collections::BTreeMap;

use crate::FrozenSurface;
use crate::LayerId;
use crate::state::GfxState;
use crate::state::GlyphLoader;
use crate::state::LayerTexts;
use crate::state::TextPaint;
use crate::state::TextPaintRequest;
use crate::state::TextRasterizer;
use crate::state::catch_up::FallbackReason;
use crate::state::text::GlyphChain;
use crate::state::text::TextPending;
use crate::state::text::TextSurface;
use crate::text::TextDraw;
use crate::text::TextLayoutFrame;
use crate::text::TextStyle;

pub struct TextRuntime {
    pub(super) text_rasterizer: std::cell::RefCell<Option<TextRasterizer>>,

    pub(super) glyph_loader: Option<GlyphLoader>,

    pub style: TextStyle,

    pub(super) style_slots: [TextStyle; 8],

    pub(super) style_slot: usize,

    pub(super) vertical_text: bool,

    pub(super) text_pending: Option<TextPending>,

    pub(super) current_text: LayerId,

    pub(super) text_surface: TextSurface,

    pub(super) text_layout_cache: std::cell::RefCell<Option<(u64, TextLayoutFrame)>>,

    pub(super) text_revision_seq: u64,

    pub text_draws: BTreeMap<LayerId, LayerTexts>,

    pub(super) text_draws_rev: u64,

    pub(super) text_draws_cache: std::cell::RefCell<Option<(u64, std::sync::Arc<[crate::text::TextDraw]>)>>,

    pub(super) glyph_chains: BTreeMap<LayerId, GlyphChain>,

    pub(super) chain_diag_budget: u8,

    pub(super) font_families: Vec<Vec<u8>>,

    pub(super) font_default_name: Option<Vec<u8>>,

    pub(super) font_engine_families: Vec<Vec<u8>>,
}

impl TextRuntime {
    pub(crate) fn paint_frozen_texts(
        &self,
        surface: FrozenSurface,
        texts: &[TextDraw],
    ) -> Result<FrozenSurface, FallbackReason> {
        if texts.is_empty() {
            return Ok(surface);
        }
        let mut rasterizer = self.text_rasterizer.borrow_mut();
        let Some(rasterize) = rasterizer.as_mut() else {
            return Err(FallbackReason::TextUnavailable);
        };
        let mut painted = surface;
        for draw in texts {
            painted = GfxState::paint_draw(rasterize, painted, draw)?;
        }
        Ok(painted)
    }
    pub(crate) fn text_pending(&self, id: &LayerId) -> bool {
        self.text_draws.get(id).is_some_and(|t| !t.draws.is_empty())
            || self.text_surface.layer.as_ref() == Some(id) && !self.text_surface.glyphs.is_empty()
    }
    pub fn set_glyph_loader(&mut self, load: impl Fn(&[u8]) -> Option<std::rc::Rc<crate::surface::Texture>> + 'static) {
        self.glyph_loader = Some(Box::new(load));
    }
    pub(crate) fn bump_text_draws(&mut self) {
        self.text_draws_rev = self.text_draws_rev.wrapping_add(1);
    }
    pub fn set_vertical_text(&mut self, active: bool) {
        self.vertical_text = active;
    }
    pub fn set_font_selection_meta(&mut self, default_name: Option<Vec<u8>>, engine_families: Vec<Vec<u8>>) {
        self.font_default_name = default_name;
        self.font_engine_families = engine_families;
    }
    pub fn set_text_rasterizer(&mut self, rasterize: impl FnMut(TextPaintRequest<'_>) -> Option<TextPaint> + 'static) {
        *self.text_rasterizer.borrow_mut() = Some(Box::new(rasterize));
    }
}
