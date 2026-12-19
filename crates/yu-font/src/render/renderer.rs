use std::sync::Arc;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::CacheLimits;
use crate::CacheStats;
use crate::DrawMode;
use crate::FaceId;
use crate::FaceOrigin;
use crate::FontSource;
use crate::GlyphBitmap;
use crate::GlyphCache;
use crate::GlyphKey;
use crate::GlyphRun;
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

    pub fn render_run(&mut self, text: &str, style: &TextStyle, policy: StylePolicy) -> Result<GlyphRun, Diag> {
        style.validate(policy)?;
        if text.contains('\n') || text.contains('\r') {
            return Err(Diag::unimplemented(code::font::UNIMPLEMENTED, Boundary::Domain)
                .with_detail("line breaking is outside yu-font; render each line separately"));
        }
        if text.is_empty() {
            return Ok(GlyphRun {
                width: 1,
                height: 1,
                baseline_x: 0,
                baseline_y: 1,
                rgba: vec![0; 4],
                advance: 0,
            });
        }

        let images: Vec<Arc<GlyphImage>> = if style.gradation_scope == GradationScope::WholeRun {
            let bases: Vec<GlyphBitmap> = text
                .chars()
                .map(|ch| self.rasterize_base(ch, style))
                .collect::<Result<Vec<_>, _>>()?;
            let (min_top, max_bottom) = bases.iter().fold((0i32, 0i32), |(lo, hi), base| {
                let g = compose_glyph(base.clone(), style, None);
                (lo.min(g.top), hi.max(g.top + g.height as i32))
            });

            bases
                .into_iter()
                .map(|base| Arc::new(compose_glyph(base, style, Some((min_top as f32, max_bottom as f32)))))
                .collect()
        } else {
            let mut out = Vec::with_capacity(text.chars().count());
            for ch in text.chars() {
                out.push(self.render_glyph(ch, style, policy)?);
            }
            out
        };

        let mut pen: i64 = 0;
        let mut placed: Vec<(i64, &Arc<GlyphImage>)> = Vec::with_capacity(images.len());
        let mut prev_gid: Option<u16> = None;
        for (i, (ch, img)) in text.chars().zip(images.iter()).enumerate() {
            if i > 0 && style.kerning == crate::style::Kerning::Font {
                if let (Some(left), Ok(Some(right))) = (prev_gid, self.source.glyph_index(style.face, ch)) {
                    let k = self.source.kerning_units(style.face, left, right)?;
                    if k != 0 {
                        let upem = self.source.units_per_em(style.face)?;
                        if upem != 0 {
                            pen += i64::from(k) * i64::from(style.sy) * 256 / i64::from(upem);
                        }
                    }
                }
            }
            placed.push((pen, img));
            pen += i64::from(img.advance);
            prev_gid = self.source.glyph_index(style.face, ch).ok().flatten();
        }

        let mut min_left = 0i32;
        let mut max_right = 1i32;
        let mut min_top = 0i32;
        let mut max_bottom = 1i32;
        for (pen, img) in &placed {
            let x = (*pen / 256) as i32 + img.left;
            min_left = min_left.min(x);
            max_right = max_right.max(x + img.width as i32);
            min_top = min_top.min(img.top);
            max_bottom = max_bottom.max(img.top + img.height as i32);
        }
        let width = (max_right - min_left).max(1) as u32;
        let height = (max_bottom - min_top).max(1) as u32;
        let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
        let blend = style.draw_mode == DrawMode::Blend;
        for (pen, img) in placed {
            let x = (pen / 256) as i32 + img.left - min_left;
            let y = img.top - min_top;
            img.draw_onto(&mut rgba, width, height, x, y, blend);
        }
        Ok(GlyphRun {
            width,
            height,
            baseline_x: -min_left,
            baseline_y: -min_top,
            rgba,
            advance: (pen.clamp(i64::from(i32::MIN), i64::from(i32::MAX))) as i32,
        })
    }
}
