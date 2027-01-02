use std::collections::BTreeMap;

use crate::layer::LayerId;
use crate::state::GlyphLoader;
use crate::state::LayerTexts;
use crate::state::TextRasterizer;
use crate::state::text::GlyphChain;
use crate::state::text::TextPending;
use crate::state::text::TextSurface;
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
