use std::collections::BTreeMap;

use yu_font::DrawMode;
#[cfg(feature = "backend-wgpu")]
use yu_font::Gradation;
#[cfg(feature = "backend-wgpu")]
use yu_font::Rgb;
use yu_font::StylePolicy;
use yu_gfx::TextDraw;

use crate::core::text::FaceFallback;
use crate::core::text::GlyphMask;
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
        let decoded = self.decode_display_cached(&draw.bytes);
        let (chars, invalid) = (&decoded.chars, decoded.invalid);
        if invalid > 0 {
            stats.missing += invalid;
            stats.note("text.decode_invalid");
        }
        let mut pen_x = draw.x as i32;
        let baseline = draw.y as i32 + ascent;

        let renderer = self.renderer.as_mut().expect("ensured above");
        for ch in chars {
            let rendered = renderer.render_glyph(*ch, &font_style, StylePolicy::Reference);
            match rendered {
                Ok(image) => {
                    let gx = pen_x + image.left;
                    let gy = baseline + image.top;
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

                    let step = ((image.advance as f32) / 256.0).round() as i32;
                    pen_x += step.max(0);
                    stats.glyphs += 1;
                }
                Err(diag) => {
                    stats.missing += 1;
                    stats.note(&format!("text.glyph_missing: {}", diag.code));
                }
            }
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

    pub(crate) fn collect_glyphs_skipping_missing(
        &mut self,
        draw: &TextDraw,
    ) -> Result<(Vec<GlyphPlacement>, usize), String> {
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
        let decoded = self.decode_display_cached(&draw.bytes);
        if decoded.invalid > 0 {
            return Err("text.decode_invalid".to_string());
        }
        let mut pen_x = draw.x as i32;
        let baseline = draw.y as i32 + ascent;
        let renderer = self.renderer.as_mut().expect("ensured above");
        let mut out = Vec::new();
        let mut missing = 0usize;
        for ch in &decoded.chars {
            let mask = renderer
                .render_glyph_mask(*ch, &font_style)
                .ok()
                .flatten()
                .map(|(coverage, tint)| GlyphMask { coverage, tint });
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
                    mask: mask.clone(),
                });
            }
            let step = ((image.advance as f32) / 256.0).round() as i32;
            pen_x += step.max(0);
        }
        Ok((out, missing))
    }

    #[cfg(feature = "backend-wgpu")]
    pub(crate) fn collect_layout_glyphs_skipping_missing(
        &mut self,
        layout: &yu_gfx::TextLayoutFrame,
    ) -> Result<(Vec<GlyphPlacement>, usize), String> {
        use crate::core::text::layout_paint::LayoutGlyphStyle;

        let to = layout.glyphs.len();
        let prepared = self
            .resolve_layout_styles(layout, 0, to)
            .map_err(|failure| failure.reason)?
            .styles;
        let decoded: Vec<Option<char>> = layout
            .glyphs
            .iter()
            .map(|glyph| self.decode_display_char(&glyph.bytes))
            .collect();
        let renderer = self.renderer.as_mut().expect("ensured above");
        let mut out = Vec::new();
        let mut missing = 0usize;
        for ((glyph, ch), style) in layout.glyphs.iter().zip(decoded).zip(prepared) {
            let Some(ch) = ch else {
                missing += 1;
                continue;
            };
            let LayoutGlyphStyle { mut style, ascent } = style;
            style.color = Rgb::from_rgb_u32(glyph.style.fg & 0x00ff_ffff);
            style.color2 = Rgb::from_rgb_u32(glyph.style.bg & 0x00ff_ffff);
            style.gradation =
                Gradation::from_script(i64::from(glyph.style.gradation)).unwrap_or(Gradation::Direction { octant: 1 });
            let blended = style.draw_mode == DrawMode::Blend;
            let mask = renderer
                .render_glyph_mask(ch, &style)
                .ok()
                .flatten()
                .map(|(coverage, tint)| GlyphMask { coverage, tint });
            match renderer.render_glyph(ch, &style, StylePolicy::Reference) {
                Ok(image) => out.push(GlyphPlacement {
                    x: glyph.x as i32 + image.left,
                    y: glyph.y as i32 + ascent + image.top,
                    image: std::sync::Arc::clone(&image),
                    blend: blended,
                    mask,
                }),
                Err(diag) if Self::is_skippable_glyph_error(&diag.detail) => missing += 1,
                Err(diag) => return Err(diag.detail.clone()),
            }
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
