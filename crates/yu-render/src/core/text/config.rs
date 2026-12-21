use std::collections::BTreeMap;
use std::sync::Arc;

use rustc_hash::FxHashMap;
use yu_font::FontRenderer;
use yu_font::FontSource;
use yu_font::cache::CacheLimits;
use yu_format::text::TextTransform;
use yu_format::text::TunnelTable;

use crate::core::text::composer::TextComposer;
use crate::core::tuning::RenderTuning;

impl TextComposer {
    #[must_use]
    pub fn with_tuning(tuning: RenderTuning) -> Self {
        Self {
            renderer: None,
            failure: None,
            faces: FxHashMap::default(),
            ascent_cache: FxHashMap::default(),
            decode_cache: FxHashMap::default(),
            load_ms: None,
            compose_cache: BTreeMap::new(),
            source_summary: None,
            force_font: None,
            default_font: None,
            catalog_cache: None,
            catalog_faces: None,
            tunnel: None,
            transform: None,
            cache_bytes: 0,
            base_cache: BTreeMap::new(),
            base_cache_bytes: 0,
            base_cache_enabled: tuning.text_base_cache,
            tuning,
            cache_clock: 0,
            host_font_bytes: Vec::new(),
            host_fonts_only: false,
        }
    }

    #[must_use]
    pub fn with_source(source: FontSource) -> Self {
        Self::with_source_and_tuning(source, RenderTuning::default())
    }

    #[must_use]
    pub fn with_source_and_tuning(source: FontSource, tuning: RenderTuning) -> Self {
        let mut renderer = FontRenderer::new(source, CacheLimits::default());
        renderer.set_trace(tuning.font_trace);
        renderer.set_fallback(tuning.font_fallback);
        Self {
            renderer: Some(renderer),
            failure: None,
            faces: FxHashMap::default(),
            ascent_cache: FxHashMap::default(),
            decode_cache: FxHashMap::default(),
            load_ms: None,
            compose_cache: BTreeMap::new(),
            source_summary: None,
            force_font: None,
            default_font: None,
            catalog_cache: None,
            catalog_faces: None,
            tunnel: None,
            transform: None,
            cache_bytes: 0,
            base_cache: BTreeMap::new(),
            base_cache_bytes: 0,
            base_cache_enabled: tuning.text_base_cache,
            tuning,
            cache_clock: 0,
            host_font_bytes: Vec::new(),
            host_fonts_only: false,
        }
    }

    pub fn set_host_fonts_only(&mut self, only: bool) {
        if self.host_fonts_only == only {
            return;
        }
        self.host_fonts_only = only;
        if only {
            self.failure = None;
            self.rebuild_source();
        }
    }

    pub fn host_fonts_only(&self) -> bool {
        self.host_fonts_only
    }

    pub fn available(&mut self) -> bool {
        self.ensure()
    }

    pub fn warm(&mut self) -> bool {
        let ok = self.ensure();

        let _ = self.load_ms.take();
        ok
    }

    #[must_use]
    pub fn failure(&self) -> Option<&str> {
        self.failure.as_deref()
    }

    #[must_use]
    pub fn source_summary(&self) -> Option<&str> {
        self.source_summary.as_deref()
    }

    #[must_use]
    pub fn glyph_cache_stats(&self) -> Option<yu_font::CacheStats> {
        self.renderer.as_ref().map(|renderer| renderer.cache_stats())
    }

    pub fn set_force_font(&mut self, family: Option<String>) {
        self.force_font = family;
        self.invalidate_font_caches(false);
    }

    pub fn set_default_font(&mut self, family: Option<String>) {
        if self.default_font == family {
            return;
        }
        self.default_font = family;
        self.invalidate_font_caches(true);
    }

    pub fn set_tunnel(&mut self, tunnel: Option<TunnelTable>) {
        if self.tunnel == tunnel {
            return;
        }
        self.tunnel = tunnel;
        self.compose_cache.clear();
        self.base_cache.clear();
        self.decode_cache.clear();
        self.cache_bytes = 0;
        self.base_cache_bytes = 0;
    }

    pub fn set_transform(&mut self, transform: Option<Arc<TextTransform>>) {
        if self.transform == transform {
            return;
        }
        self.transform = transform;
        self.compose_cache.clear();
        self.base_cache.clear();
        self.decode_cache.clear();
        self.cache_bytes = 0;
        self.base_cache_bytes = 0;
    }
}
