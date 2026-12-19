use std::collections::BTreeMap;
use std::time::Instant;

use yu_font::DrawMode;
use yu_font::StylePolicy;
use yu_gfx::TextDraw;

use crate::core::text::FaceFallback;
use crate::core::text::GlyphPlacement;
use crate::core::text::Rc;
use crate::core::text::TextComposer;
use crate::core::text::TextPaintStats;
use crate::core::text::touch_rect;
use crate::core::texture::Texture;

pub(crate) struct GlyphImagePaint<'p> {
    pub w: u32,
    pub h: u32,
    pub draw: &'p TextDraw,
    pub image: &'p yu_gfx::TextImage,
}

impl TextComposer {
    pub(crate) fn paint_one(&mut self, dst: &mut [u8], w: u32, h: u32, draw: &TextDraw, stats: &mut TextPaintStats) {
        if !self.ensure() {
            if let Some(why) = self.failure.clone() {
                stats.note(&format!("text.font_unavailable: {why}"));
            }
            stats.draws += 1;
            return;
        }
        if let Some(ms) = self.load_ms.take() {
            stats.note(&format!("text.font_init: {ms}ms"));
        }
        let Some((font_style, sy, fallback)) = self.font_style(&draw.style) else {
            stats.draws += 1;
            stats.note("text.font_missing");
            return;
        };
        match &fallback {
            FaceFallback::None => {}
            FaceFallback::Name(bytes) => {
                stats.note(&format!("text.font.name_fallback: {}", String::from_utf8_lossy(bytes)))
            }
        }
        let Some(ascent) = self.ascent_px(font_style.face, sy) else {
            stats.draws += 1;
            stats.note("text.metrics_unavailable");
            return;
        };
        let blended = font_style.draw_mode == DrawMode::Blend;

        let (offsets, passes) = draw.composite_offsets();
        let decoded = self.decode_display_cached(draw.codec, &draw.bytes);
        let (chars, invalid) = (&decoded.chars, decoded.invalid);
        if invalid > 0 {
            stats.missing += invalid;
            stats.note("text.decode_invalid");
        }
        let mut pen_x = draw.x as i32;
        let baseline = draw.y as i32 + ascent;

        let timing = self.tuning.p8_timing;
        let renderer = self.renderer.as_mut().expect("ensured above");
        let mut drew_any = false;
        let mut dbg_glyph_ns: u128 = 0;
        let mut dbg_draw_ns: u128 = 0;
        for ch in chars {
            let tg = timing.then(Instant::now);
            let rendered = renderer.render_glyph(*ch, &font_style, StylePolicy::Reference);
            if let Some(tg) = tg {
                dbg_glyph_ns += tg.elapsed().as_nanos();
            }
            match rendered {
                Ok(image) => {
                    let gx = pen_x + image.left;
                    let gy = baseline + image.top;
                    let td = timing.then(Instant::now);
                    for &(dx, dy) in &offsets[..passes] {
                        image.draw_onto(dst, w, h, gx + dx, gy + dy, blended);
                        touch_rect(
                            &mut stats.dirty,
                            gx + dx,
                            gy + dy,
                            image.width as i32,
                            image.height as i32,
                            w,
                            h,
                        );
                    }
                    if let Some(td) = td {
                        dbg_draw_ns += td.elapsed().as_nanos();
                    }
                    let step = ((image.advance as f32) / 256.0).round() as i32;
                    pen_x += step.max(0);
                    stats.glyphs += 1;
                    drew_any = true;
                }
                Err(diag) => {
                    stats.missing += 1;
                    stats.note(&format!("text.glyph_missing: {}", diag.code));
                }
            }
        }
        let _ = drew_any;
        if timing && dbg_glyph_ns + dbg_draw_ns > 500_000 {
            log::trace!(
                target: "yu-render",
                "[p8] draw chars={} glyph={}us onto={}us passes={}",
                chars.len(),
                dbg_glyph_ns / 1000,
                dbg_draw_ns / 1000,
                passes
            );
        }
        stats.draws += 1;
    }

    pub fn collect_glyphs(&mut self, draw: &TextDraw) -> Result<Vec<GlyphPlacement>, String> {
        self.collect_glyphs_skipping_missing(draw).and_then(|(items, missing)| {
            if missing > 0 {
                Err(format!("text.glyph_missing: {missing}"))
            } else {
                Ok(items)
            }
        })
    }

    pub(crate) fn is_skippable_glyph_error(reason: &str) -> bool {
        reason.contains("has no glyph in face") || reason.ends_with("font.glyph_missing") || reason.contains("no glyph")
    }

    pub fn collect_glyphs_skipping_missing(&mut self, draw: &TextDraw) -> Result<(Vec<GlyphPlacement>, usize), String> {
        if draw.image.is_some() {
            return Err("text.image_glyph_not_gpu".to_string());
        }
        if !self.ensure() {
            return Err(self
                .failure
                .clone()
                .unwrap_or_else(|| "text.font_unavailable".to_string()));
        }
        let Some((font_style, sy, _fallback)) = self.font_style(&draw.style) else {
            return Err("text.font_missing".to_string());
        };
        let Some(ascent) = self.ascent_px(font_style.face, sy) else {
            return Err("text.metrics_unavailable".to_string());
        };
        let blended = font_style.draw_mode == DrawMode::Blend;
        let (offsets, passes) = draw.composite_offsets();
        let decoded = self.decode_display_cached(draw.codec, &draw.bytes);
        if decoded.invalid > 0 {
            return Err("text.decode_invalid".to_string());
        }
        let mut pen_x = draw.x as i32;
        let baseline = draw.y as i32 + ascent;
        let renderer = self.renderer.as_mut().expect("ensured above");
        let mut out = Vec::new();
        let mut missing = 0usize;
        for ch in &decoded.chars {
            let image = match renderer.render_glyph(*ch, &font_style, StylePolicy::Reference) {
                Ok(image) => image,

                Err(d) if Self::is_skippable_glyph_error(&d.detail) => {
                    missing += 1;
                    continue;
                }
                Err(d) => return Err(d.detail.clone()),
            };
            let gx = pen_x + image.left;
            let gy = baseline + image.top;
            for &(dx, dy) in &offsets[..passes] {
                out.push(GlyphPlacement {
                    x: gx + dx,
                    y: gy + dy,
                    image: std::sync::Arc::clone(&image),
                    blend: blended,
                });
            }
            let step = ((image.advance as f32) / 256.0).round() as i32;
            pen_x += step.max(0);
        }
        Ok((out, missing))
    }

    pub(crate) fn paint_image(
        &self,
        dst: &mut [u8],
        params: GlyphImagePaint<'_>,
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
        stats: &mut TextPaintStats,
    ) {
        let GlyphImagePaint { w, h, draw, image } = params;
        stats.draws += 1;
        let Some(src) = images.get(&image.asset) else {
            stats.missing += 1;
            stats.note("text.image_missing");
            log::debug!(
                target: "yu-render",
                "[text-image] missing image glyph asset: {}",
                String::from_utf8_lossy(&image.asset)
            );
            return;
        };

        let Some(glyph) = yu_gfx::surface::glyph::ImageGlyph::new(image, src) else {
            stats.missing += 1;
            stats.note("text.image_size_unknown");
            return;
        };
        let yu_gfx::SizeU32 { width: tw, height: th } = glyph.size();
        touch_rect(
            &mut stats.dirty,
            draw.x as i32,
            draw.y as i32,
            tw as i32,
            th as i32,
            w,
            h,
        );
        if glyph.paint(dst, w, h, draw.x, draw.y) {
            stats.glyphs += 1;
        } else {
            stats.note("text.image_blank");
        }
    }
}
