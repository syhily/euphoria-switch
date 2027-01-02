use std::collections::BTreeMap;

use rustc_hash::FxHashMap;
use yu_font::FontRenderer;
use yu_format::text::TunnelTable;
use yu_gfx::LayerId;
use yu_gfx::Pixels;
use yu_gfx::TextDraw;
use yu_gfx::TextLayoutFrame;

use crate::core::RenderTuning;
use crate::core::text::ComposeCacheEntry;
use crate::core::text::DecodedDisplay;
use crate::core::text::FaceFallback;
use crate::core::text::FaceKey;
use crate::core::text::Rc;
use crate::core::text::TextPaintStats;
use crate::core::text::base_cache::BaseCacheEntry;
use crate::core::texture::Texture;

pub struct TextComposer {
    pub renderer: Option<FontRenderer>,
    pub(super) failure: Option<String>,
    pub faces: FxHashMap<FaceKey, Option<(yu_font::FaceId, FaceFallback)>>,
    pub(super) ascent_cache: FxHashMap<(yu_font::FaceId, u16), Option<i32>>,
    pub(super) decode_cache: FxHashMap<u64, Rc<DecodedDisplay>>,
    pub compose_cache: BTreeMap<LayerId, ComposeCacheEntry>,
    pub(super) default_font: Option<String>,
    pub(super) catalog_cache: Option<Vec<Vec<u8>>>,
    pub catalog_faces: Option<Vec<yu_font::FaceId>>,
    pub(super) tunnel: Option<TunnelTable>,
    pub(super) cache_bytes: u64,
    pub(super) base_cache: BTreeMap<(LayerId, u64), BaseCacheEntry>,
    pub(super) base_cache_bytes: u64,
    pub(super) base_cache_enabled: bool,
    pub(super) tuning: RenderTuning,
    pub(super) host_font_bytes: Vec<std::sync::Arc<Vec<u8>>>,
    pub(super) cache_clock: u64,
    pub(super) glyph_sheet: Option<std::sync::Arc<yu_font::GlyphSheet>>,
    pub(super) prefetch: Option<yu_font::GlyphPrefetch>,
    pub(super) prefetch_store: Option<std::sync::Arc<yu_font::GlyphStore>>,
    pub(super) prefetch_fonts: Vec<std::sync::Arc<Vec<u8>>>,
    pub(super) queued: rustc_hash::FxHashSet<yu_font::GlyphKey>,
    pub(super) prefetch_page: Option<(Vec<u8>, yu_gfx::TextStyle)>,
}

impl Default for TextComposer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextComposer {
    pub fn cpu_bytes(&self) -> (u64, u64, usize, usize) {
        let sheet = self.glyph_sheet.as_ref().map_or(0, |sheet| sheet.block_cache_bytes());
        let host_fonts: usize = self.host_font_bytes.iter().map(|bytes| bytes.len()).sum();
        (self.cache_bytes, self.base_cache_bytes, sheet, host_fonts)
    }

    #[cfg(feature = "backend-wgpu")]
    pub(crate) fn glyph_sheet_stats(&self) -> (u64, u64, usize) {
        self.glyph_sheet
            .as_ref()
            .map_or((0, 0, 0), |sheet| sheet.block_cache_stats())
    }

    #[must_use]
    pub fn new() -> Self {
        Self::with_tuning(RenderTuning::default())
    }

    pub fn compose_layer_layout_owned(&mut self, base: Texture, layout: &TextLayoutFrame) -> (Texture, TextPaintStats) {
        let mut out = base;
        let stats = self.paint_layout(&mut out.rgba, out.width, out.height, layout);
        (out, stats)
    }

    pub fn compose_layer(
        &mut self,
        base: &Texture,
        draws: &[TextDraw],
        layout: Option<&TextLayoutFrame>,
    ) -> (Option<Texture>, TextPaintStats) {
        self.compose_layer_assets(base, draws, layout, &BTreeMap::new())
    }

    pub fn compose_layer_assets(
        &mut self,
        base: &Texture,
        draws: &[TextDraw],
        layout: Option<&TextLayoutFrame>,
        images: &BTreeMap<Vec<u8>, Pixels>,
    ) -> (Option<Texture>, TextPaintStats) {
        let refs: Vec<&TextDraw> = draws.iter().collect();
        self.compose_layer_refs_assets(base, &refs, layout, images)
    }

    pub fn compose_layer_refs_assets(
        &mut self,
        base: &Texture,
        draws: &[&TextDraw],
        layout: Option<&TextLayoutFrame>,
        images: &BTreeMap<Vec<u8>, Pixels>,
    ) -> (Option<Texture>, TextPaintStats) {
        if draws.is_empty() && layout.is_none() {
            return (None, TextPaintStats::default());
        }
        let mut out = base.clone();
        let mut stats = self.paint_draw_refs_assets(&mut out.rgba, out.width, out.height, draws, images);
        if let Some(layout) = layout {
            stats.merge(self.paint_layout(&mut out.rgba, out.width, out.height, layout));
        }
        (Some(out), stats)
    }
}
