use std::collections::HashMap;
use std::sync::Arc;

use yu_diag::Diag;

use crate::CacheLimits;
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
use crate::store::Claim;
use crate::store::GlyphStore;

type ShapeKey = (FaceId, char, u16, u16, bool, i16, crate::style::AaMode);

const SHAPE_CACHE_MAX_ENTRIES: usize = 8192;

pub struct FontRenderer {
    pub(super) source: FontSource,
    pub(super) rasterizer: Rasterizer,
    pub(super) cache: GlyphCache,
    pub(super) fallback: bool,
    pub(super) fallback_memo: std::collections::HashMap<(FaceId, char), Option<FaceId>>,
    shapes: HashMap<ShapeKey, Arc<GlyphBitmap>>,
    store: Option<Arc<GlyphStore>>,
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
            shapes: HashMap::new(),
            store: None,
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

    pub fn set_store(&mut self, store: Option<Arc<GlyphStore>>) {
        self.store = store;
    }

    #[must_use]
    pub fn source(&self) -> &FontSource {
        &self.source
    }

    pub fn clear_cache(&mut self) {
        self.cache.clear();
        self.shapes.clear();
        if let Some(store) = &self.store {
            store.clear();
        }
    }

    #[must_use]
    pub fn has_glyph(&self, key: &GlyphKey) -> bool {
        self.cache.contains(key) || self.store.as_ref().is_some_and(|store| store.get(key).is_some())
    }

    pub fn render_glyph(&mut self, ch: char, style: &TextStyle, policy: StylePolicy) -> Result<Arc<GlyphImage>, Diag> {
        style.validate(policy)?;
        if style.gradation_scope == GradationScope::WholeRun {
            let base = self.rasterize_base(ch, style)?;
            return Ok(Arc::new(compose_glyph(&base, style, None)));
        }
        let key = GlyphKey::from_style(ch, style);
        if let Some(hit) = self.cache.get(&key) {
            return Ok(hit);
        }
        let Some(store) = self.store.clone() else {
            let image = self.render_owned(ch, style)?;
            return Ok(self.cache.insert(key, image));
        };
        match store.claim(&key) {
            Claim::Ready(image) => Ok(self.cache.insert(key, image)),
            Claim::Busy => match store.wait_busy(&key) {
                Some(image) => Ok(self.cache.insert(key, image)),
                None => {
                    let image = self.render_owned(ch, style)?;
                    store.complete(key, Arc::clone(&image));
                    Ok(self.cache.insert(key, image))
                }
            },
            Claim::Claimed => match self.render_owned(ch, style) {
                Ok(image) => {
                    store.complete(key, Arc::clone(&image));
                    Ok(self.cache.insert(key, image))
                }
                Err(diag) => {
                    store.abandon(&key);
                    Err(diag)
                }
            },
        }
    }

    fn render_owned(&mut self, ch: char, style: &TextStyle) -> Result<Arc<GlyphImage>, Diag> {
        let base = self.rasterize_base(ch, style)?;
        Ok(Arc::new(compose_glyph(&base, style, None)))
    }

    pub(super) fn rasterize_base(&mut self, ch: char, style: &TextStyle) -> Result<Arc<GlyphBitmap>, Diag> {
        let params = RasterParams {
            sx: style.sx,
            sy: style.sy,
            bold: style.bold,
            italic: style.italic,
            aa: style.aa,
        };
        let shape = (
            style.face,
            ch,
            params.sx,
            params.sy,
            params.bold,
            params.italic.quantized(),
            params.aa,
        );
        if let Some(hit) = self.shapes.get(&shape) {
            return Ok(Arc::clone(hit));
        }
        let base = match self.rasterizer.rasterize(&self.source, style.face, ch, params) {
            Ok(base) => base,
            Err(diag) if self.fallback && diag.code == code::font::GLYPH_MISSING => {
                let Some(face) = self.fallback_face(style.face, ch) else {
                    return Err(diag);
                };

                self.rasterizer.rasterize(&self.source, face, ch, params)?
            }
            Err(diag) => return Err(diag),
        };
        let base = Arc::new(base);
        if self.shapes.len() >= SHAPE_CACHE_MAX_ENTRIES {
            self.shapes.clear();
        }
        self.shapes.insert(shape, Arc::clone(&base));
        Ok(base)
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
