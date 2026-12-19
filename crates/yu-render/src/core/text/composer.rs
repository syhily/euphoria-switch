use std::collections::BTreeMap;
use std::sync::Arc;

use rustc_hash::FxHashMap;
use yu_font::FontRenderer;
use yu_format::Codec;
use yu_format::text::TextTransform;
use yu_format::text::TunnelTable;
use yu_gfx::LayerId;
use yu_gfx::TextDraw;
use yu_gfx::TextLayoutFrame;

use crate::core::RenderTuning;
use crate::core::text::ComposeCacheEntry;
use crate::core::text::ComposeFrameStats;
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

    pub(super) decode_cache: FxHashMap<(Codec, u64), Rc<DecodedDisplay>>,

    pub(super) load_ms: Option<u128>,

    pub compose_cache: BTreeMap<LayerId, ComposeCacheEntry>,

    pub(super) source_summary: Option<String>,

    pub(super) force_font: Option<String>,

    pub(super) default_font: Option<String>,

    pub(super) catalog_cache: Option<Vec<Vec<u8>>>,

    pub catalog_faces: Option<Vec<yu_font::FaceId>>,

    pub(super) tunnel: Option<TunnelTable>,

    pub(super) transform: Option<Arc<TextTransform>>,

    pub(super) cache_bytes: u64,

    pub(super) base_cache: BTreeMap<(LayerId, u64), BaseCacheEntry>,
    pub(super) base_cache_bytes: u64,

    pub(super) base_cache_enabled: bool,

    pub(super) tuning: RenderTuning,

    pub(super) host_font_bytes: Vec<Vec<u8>>,

    pub(super) cache_clock: u64,

    pub(super) frame_stats: ComposeFrameStats,
}

impl Default for TextComposer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextComposer {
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
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
    ) -> (Option<Texture>, TextPaintStats) {
        let refs: Vec<&TextDraw> = draws.iter().collect();
        self.compose_layer_refs_assets(base, &refs, layout, images)
    }

    pub fn compose_layer_refs(
        &mut self,
        base: &Texture,
        draws: &[&TextDraw],
        layout: Option<&TextLayoutFrame>,
    ) -> (Option<Texture>, TextPaintStats) {
        self.compose_layer_refs_assets(base, draws, layout, &BTreeMap::new())
    }

    pub fn compose_layer_refs_assets(
        &mut self,
        base: &Texture,
        draws: &[&TextDraw],
        layout: Option<&TextLayoutFrame>,
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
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

    pub fn begin_frame_stats(&mut self) {
        self.frame_stats = ComposeFrameStats::default();
    }

    #[must_use]
    pub fn take_frame_stats(&mut self) -> ComposeFrameStats {
        std::mem::replace(&mut self.frame_stats, ComposeFrameStats::default())
    }
}
