use std::collections::BTreeMap;

use rustc_hash::FxHashMap;
use yu_font::FontRenderer;
use yu_font::FontSource;
use yu_font::cache::CacheLimits;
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
            default_font: None,
            catalog_cache: None,
            catalog_faces: None,
            tunnel: None,
            cache_bytes: 0,
            #[cfg(feature = "backend-wgpu")]
            base_cache: BTreeMap::new(),
            #[cfg(feature = "backend-wgpu")]
            base_cache_bytes: 0,
            #[cfg(feature = "backend-wgpu")]
            base_cache_enabled: true,
            tuning,
            cache_clock: 0,
            host_font_bytes: Vec::new(),
            host_fonts_only: false,
            prefetch: None,
            prefetch_store: None,
            prefetch_fonts: Vec::new(),
            queued: rustc_hash::FxHashSet::default(),
            prefetch_page: None,
        }
    }

    #[must_use]
    pub fn with_source(source: FontSource) -> Self {
        Self::with_source_and_tuning(source, RenderTuning::default())
    }

    #[must_use]
    pub fn with_source_and_tuning(source: FontSource, tuning: RenderTuning) -> Self {
        let mut renderer = FontRenderer::new(source, CacheLimits::default());
        renderer.set_fallback(tuning.font_fallback);
        Self {
            renderer: Some(renderer),
            failure: None,
            faces: FxHashMap::default(),
            ascent_cache: FxHashMap::default(),
            decode_cache: FxHashMap::default(),
            load_ms: None,
            compose_cache: BTreeMap::new(),
            default_font: None,
            catalog_cache: None,
            catalog_faces: None,
            tunnel: None,
            cache_bytes: 0,
            #[cfg(feature = "backend-wgpu")]
            base_cache: BTreeMap::new(),
            #[cfg(feature = "backend-wgpu")]
            base_cache_bytes: 0,
            #[cfg(feature = "backend-wgpu")]
            base_cache_enabled: true,
            tuning,
            cache_clock: 0,
            host_font_bytes: Vec::new(),
            host_fonts_only: false,
            prefetch: None,
            prefetch_store: None,
            prefetch_fonts: Vec::new(),
            queued: rustc_hash::FxHashSet::default(),
            prefetch_page: None,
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
        #[cfg(feature = "backend-wgpu")]
        {
            self.base_cache.clear();
        }
        self.decode_cache.clear();
        self.cache_bytes = 0;
        #[cfg(feature = "backend-wgpu")]
        {
            self.base_cache_bytes = 0;
        }
    }
}
