use std::collections::BTreeMap;

use yu_font::DrawMode;
use yu_font::Gradation;
use yu_font::Rgb;
use yu_font::StylePolicy;
use yu_font::TextStyle as FontStyle;
use yu_gfx::TextDraw;
use yu_gfx::TextLayoutFrame;

use crate::core::text::FaceFallback;
use crate::core::text::Rc;
use crate::core::text::TextComposer;
use crate::core::text::TextPaintStats;
use crate::core::text::glyph_paint::GlyphImagePaint;
use crate::core::text::touch_rect;
use crate::core::texture::Texture;

pub(crate) struct LayoutPaintSpan {
    pub w: u32,
    pub h: u32,
    pub blend_override: Option<bool>,
    pub from: usize,
    pub to: usize,
}

pub(crate) struct LayoutGlyphStyle {
    pub style: FontStyle,
    pub ascent: i32,
}

pub(crate) struct LayoutStyles {
    pub styles: Vec<LayoutGlyphStyle>,
    pub notes: Vec<String>,
}

pub(crate) struct LayoutStyleFailure {
    pub reason: String,
    pub notes: Vec<String>,
}

type CachedFontStyle = ((u16, u16, bool, bool), FontStyle, i32);
impl TextComposer {
    pub(crate) fn paint_draw_refs_assets(
        &mut self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        draws: &[&TextDraw],
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
    ) -> TextPaintStats {
        let mut stats = TextPaintStats::default();
        if w == 0 || h == 0 || dst.len() < (w as usize) * (h as usize) * 4 {
            return stats;
        }
        for draw in draws {
            if let Some(image) = &draw.image {
                self.paint_image(dst, GlyphImagePaint { w, h, draw, image }, images, &mut stats);
            } else {
                self.paint_one(dst, w, h, draw, &mut stats);
            }
        }
        stats
    }

    pub(crate) fn paint_layout(&mut self, dst: &mut [u8], w: u32, h: u32, layout: &TextLayoutFrame) -> TextPaintStats {
        self.paint_layout_with(dst, w, h, layout, None)
    }

    pub(crate) fn paint_layout_with(
        &mut self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        layout: &TextLayoutFrame,
        blend_override: Option<bool>,
    ) -> TextPaintStats {
        let visible = layout.glyphs.len();
        match self.paint_layout_range(
            dst,
            LayoutPaintSpan {
                w,
                h,
                blend_override,
                from: 0,
                to: visible,
            },
            layout,
        ) {
            Ok(stats) | Err(stats) => stats,
        }
    }

    pub(crate) fn paint_layout_range(
        &mut self,
        dst: &mut [u8],
        params: LayoutPaintSpan,
        layout: &TextLayoutFrame,
    ) -> Result<TextPaintStats, TextPaintStats> {
        let LayoutPaintSpan {
            w,
            h,
            blend_override,
            from,
            to,
        } = params;
        let mut stats = TextPaintStats::default();
        if w == 0 || h == 0 || dst.len() < (w as usize) * (h as usize) * 4 {
            return Err(stats);
        }
        let prepared = match self.resolve_layout_styles(layout, from, to) {
            Ok(resolved) => {
                for note in resolved.notes {
                    stats.note(&note);
                }
                resolved.styles
            }
            Err(failure) => {
                for note in failure.notes {
                    stats.note(&note);
                }
                stats.note(&failure.reason);
                return Err(stats);
            }
        };

        let decoded: Vec<Option<char>> = layout
            .glyphs
            .iter()
            .take(to)
            .skip(from)
            .map(|glyph| self.decode_display_char(&glyph.bytes))
            .collect();
        let renderer = self.renderer.as_mut().expect("ensured above");
        for ((glyph, ch), style) in layout.glyphs.iter().take(to).skip(from).zip(decoded).zip(prepared) {
            let Some(ch) = ch else {
                stats.missing += 1;
                stats.note("text.decode_invalid");
                continue;
            };

            let mut font_style = style.style;
            font_style.color = Rgb::from_rgb_u32(glyph.style.fg & 0x00ff_ffff);
            font_style.color2 = Rgb::from_rgb_u32(glyph.style.bg & 0x00ff_ffff);
            font_style.gradation =
                Gradation::from_script(i64::from(glyph.style.gradation)).unwrap_or(Gradation::Direction { octant: 1 });
            let blended = blend_override.unwrap_or(font_style.draw_mode == DrawMode::Blend);
            match renderer.render_glyph(ch, &font_style, StylePolicy::Reference) {
                Ok(image) => {
                    let gx = glyph.x as i32 + image.left;
                    let gy = glyph.y as i32 + style.ascent + image.top;
                    image.draw_onto(dst, w, h, gx, gy, blended);
                    touch_rect(&mut stats.dirty, gx, gy, image.width as i32, image.height as i32, w, h);
                    stats.glyphs += 1;
                }
                Err(diag) => {
                    stats.missing += 1;
                    stats.note(&format!("text.glyph_missing: {}", diag.code));
                }
            }
        }
        stats.draws = layout.chars;

        Ok(stats)
    }

    pub(crate) fn resolve_layout_styles(
        &mut self,
        layout: &TextLayoutFrame,
        from: usize,
        to: usize,
    ) -> Result<LayoutStyles, LayoutStyleFailure> {
        let mut notes = Vec::new();
        if let Some(ms) = self.load_ms.take() {
            notes.push(format!("text.font_init: {ms}ms"));
        }
        if !self.ensure() {
            let why = self
                .failure
                .clone()
                .unwrap_or_else(|| "text.font_unavailable".to_string());
            return Err(LayoutStyleFailure { reason: why, notes });
        }
        let base_style = &layout.style;

        let mut prepared: Vec<LayoutGlyphStyle> = Vec::with_capacity(to.saturating_sub(from));
        let mut style_cache: Vec<CachedFontStyle> = Vec::new();
        let mut fallback_noted = false;
        for glyph in layout.glyphs.iter().take(to).skip(from) {
            let key = (
                glyph.width.max(0) as u16,
                glyph.height.max(0) as u16,
                glyph.style.antialias,
                glyph.style.bold,
            );
            if let Some((_, font_style, ascent)) = style_cache.iter().find(|(cached, _, _)| *cached == key) {
                prepared.push(LayoutGlyphStyle {
                    style: *font_style,
                    ascent: *ascent,
                });
                continue;
            }
            let mut style = base_style.clone();
            style.size_x = i64::from(key.0);
            style.size_y = i64::from(key.1);
            style.antialias = key.2;
            style.bold = key.3;
            style.gradation = i64::from(glyph.style.gradation);
            style.color = glyph.style.fg & 0x00ff_ffff;
            style.color2 = Some(glyph.style.bg & 0x00ff_ffff);
            style.draw_mode = i64::from(glyph.draw_mode);
            let Some((font_style, sy, fallback)) = self.font_style(&style) else {
                return Err(LayoutStyleFailure {
                    reason: "text.font_missing".to_string(),
                    notes,
                });
            };
            if !fallback_noted {
                if let FaceFallback::Name(bytes) = &fallback {
                    notes.push(format!("text.font.name_fallback: {}", String::from_utf8_lossy(bytes)));
                }
                fallback_noted = true;
            }
            let Some(ascent) = self.ascent_px(font_style.face, sy) else {
                return Err(LayoutStyleFailure {
                    reason: "text.metrics_unavailable".to_string(),
                    notes,
                });
            };
            style_cache.push((key, font_style, ascent));
            prepared.push(LayoutGlyphStyle {
                style: font_style,
                ascent,
            });
        }
        Ok(LayoutStyles {
            styles: prepared,
            notes,
        })
    }
}
