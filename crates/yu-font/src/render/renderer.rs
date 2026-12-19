use std::sync::Arc;

use yu_diag::Diag;

use crate::CacheLimits;
use crate::CacheStats;
use crate::FaceId;
use crate::FaceOrigin;
use crate::FontSource;
use crate::GlyphBitmap;
use crate::GlyphCache;
use crate::GlyphKey;
use crate::GradationScope;
use crate::RasterParams;
use crate::Rasterizer;
use crate::StylePolicy;
use crate::TextStyle;
use crate::code;
use crate::image::GlyphImage;
use crate::render::FALLBACK_MEMO_CAP;
use crate::render::compose::compose_glyph;

pub struct FontRenderer {
    pub(super) source: FontSource,
    pub(super) rasterizer: Rasterizer,
    pub(super) cache: GlyphCache,

    pub(super) fallback: bool,

    pub(super) fallback_memo: std::collections::HashMap<(FaceId, char), Option<FaceId>>,
}

impl FontRenderer {
    #[must_use]
    pub fn new(source: FontSource, limits: CacheLimits) -> Self {
        Self {
            source,
            rasterizer: Rasterizer::new(),
            cache: GlyphCache::new(limits),
            fallback: false,
            fallback_memo: std::collections::HashMap::new(),
        }
    }

    pub fn set_trace(&mut self, trace: bool) {
        self.rasterizer.set_trace(trace);
    }

    pub fn set_fallback(&mut self, fallback: bool) {
        if self.fallback != fallback {
            self.fallback = fallback;

            self.cache.clear();
        }
    }

    #[must_use]
    pub fn fallback(&self) -> bool {
        self.fallback
    }

    #[must_use]
    pub fn source(&self) -> &FontSource {
        &self.source
    }

    #[must_use]
    pub fn cache_stats(&self) -> CacheStats {
        self.cache.stats()
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
    }

    pub fn render_glyph(&mut self, ch: char, style: &TextStyle, policy: StylePolicy) -> Result<Arc<GlyphImage>, Diag> {
        style.validate(policy)?;
        if style.gradation_scope == GradationScope::WholeRun {
            let base = self.rasterize_base(ch, style)?;
            return Ok(Arc::new(compose_glyph(base, style, None)));
        }
        let key = GlyphKey::from_style(ch, style);
        if let Some(hit) = self.cache.get(&key) {
            return Ok(hit);
        }
        let base = self.rasterize_base(ch, style)?;
        let image = Arc::new(compose_glyph(base, style, None));
        Ok(self.cache.insert(key, image))
    }

    pub(super) fn rasterize_base(&mut self, ch: char, style: &TextStyle) -> Result<GlyphBitmap, Diag> {
        let params = RasterParams {
            sx: style.sx,
            sy: style.sy,
            bold: style.bold,
            italic: style.italic,
            aa: style.aa,
        };
        match self.rasterizer.rasterize(&self.source, style.face, ch, params) {
            Ok(base) => Ok(base),

            Err(diag) if self.fallback && diag.code == code::font::GLYPH_MISSING => {
                let Some(face) = self.fallback_face(style.face, ch) else {
                    return Err(diag);
                };

                self.rasterizer.rasterize(&self.source, face, ch, params)
            }
            Err(diag) => Err(diag),
        }
    }

    pub(super) fn fallback_face(&mut self, primary: FaceId, ch: char) -> Option<FaceId> {
        if let Some(hit) = self.fallback_memo.get(&(primary, ch)) {
            return *hit;
        }
        let hit = self.pick_fallback_face(primary, ch);
        if self.fallback_memo.len() >= FALLBACK_MEMO_CAP {
            self.fallback_memo.clear();
        }
        self.fallback_memo.insert((primary, ch), hit);
        match hit {
            Some(face) => log::info!(
                target: "yu-font",
                "[font] U+{:04X} missing in face {} -> fallback {}",
                ch as u32,
                primary.index(),
                self.source.describe_face(face)
            ),
            None => log::debug!(
                target: "yu-font",
                "[font] U+{:04X} missing in face {} -> no fallback face",
                ch as u32,
                primary.index()
            ),
        }
        hit
    }

    pub(super) fn pick_fallback_face(&self, primary: FaceId, ch: char) -> Option<FaceId> {
        for origin in [FaceOrigin::Embedded, FaceOrigin::System] {
            for entry in self.source.catalog().iter().filter(|entry| entry.origin == origin) {
                if entry.face == primary {
                    continue;
                }
                if self.source.face_has_char(entry.face, ch) {
                    return Some(entry.face);
                }
            }
        }
        None
    }
}
