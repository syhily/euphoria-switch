use yu_font::CacheLimits;
use yu_font::FontRenderer;
use yu_font::FontSource;
use yu_font::Outline;
use yu_font::OutlineJoin;
use yu_font::Rgb;
use yu_font::StylePolicy;
use yu_font::TextStyle;

use crate::subtitles::SubtitleBitmap;
use crate::subtitles::blit_glyph;

pub struct SubtitleRasterizer {
    pub(super) renderer: FontRenderer,
    pub(super) sy: u16,
    pub(super) line_gap: u16,
    pub(super) style: TextStyle,
}

impl SubtitleRasterizer {
    pub fn new(font_bytes: &[std::sync::Arc<Vec<u8>>], viewport_h: i64) -> Result<Self, String> {
        if font_bytes.is_empty() {
            return Err("no host font bytes (not injected by the host); subtitles disabled".to_string());
        }
        let source = FontSource::from_embedded_bytes_list(font_bytes).map_err(|d| format!("font parse failed: {d}"))?;
        let preferred_key = yu_font::source::normalize_name(crate::engine::DEFAULT_HOST_FONT_FAMILY);
        let preferred = source
            .embedded_families()
            .into_iter()
            .find(|(_, name)| yu_font::source::normalize_name(name) == preferred_key)
            .map(|(id, _)| id);
        let face = preferred
            .or_else(|| source.default_face().ok())
            .or_else(|| source.catalog().first().map(|entry| entry.face))
            .ok_or_else(|| "the font source has no faces".to_string())?;
        let scale = viewport_h.max(1) as f64 / 806.0;
        let sy = ((30.0 * scale).round() as i64).clamp(16, 64) as u16;
        let outline_px = ((3.0 * scale).round() as i64).clamp(1, 6) as u8;
        let mut style = TextStyle::engine_default(face);
        style.sx = sy;
        style.sy = sy;
        style.color = Rgb::WHITE;
        style.outline = Some(Outline {
            width: outline_px,
            color: Rgb::BLACK,
            join: OutlineJoin::Round,
        });

        let mut renderer = FontRenderer::new(source, CacheLimits::default());
        renderer.set_fallback(true);
        if renderer.render_glyph('永', &style, StylePolicy::Reference).is_err() {
            style.outline = None;
        }
        Ok(Self {
            line_gap: sy + sy * 35 / 100,
            renderer,
            sy,
            style,
        })
    }

    #[must_use]
    pub fn render(&mut self, text: &str) -> SubtitleBitmap {
        let pad = self.style.outline.as_ref().map_or(2, |o| i32::from(o.width) + 2);
        let line_step = i32::from(self.line_gap);

        let mut placed: Vec<(std::sync::Arc<yu_font::GlyphImage>, i32, i32)> = Vec::new();
        let mut max_right = 0i32;
        let mut min_left = i32::MAX;
        let mut max_bottom = 0i32;
        for (index, line) in text.split('\n').enumerate() {
            let baseline = pad + i32::from(self.sy) + index as i32 * line_step;
            let mut pen_x = pad;
            for ch in line.chars() {
                let Ok(image) = self.renderer.render_glyph(ch, &self.style, StylePolicy::Reference) else {
                    pen_x += i32::from(self.sy).max(8);
                    continue;
                };
                let gx = pen_x + image.left;
                let gy = baseline + image.top;
                min_left = min_left.min(gx);
                max_right = max_right.max(gx + image.width as i32);
                max_bottom = max_bottom.max(gy + image.height as i32);
                placed.push((std::sync::Arc::clone(&image), gx, gy));
                let step = ((image.advance as f32) / 256.0).round() as i32;
                pen_x += step.max(0);
            }
            max_right = max_right.max(pen_x + pad);
            min_left = min_left.min(pad);
        }
        let min_x = min_left.min(pad).min(0);
        let shift_x = (pad - min_x).max(0);
        let width = (max_right - min_x).max(1) as u32;
        let baseline_bottom =
            pad + i32::from(self.sy) + text.split('\n').count().saturating_sub(1) as i32 * line_step + pad;
        let height = baseline_bottom.max(max_bottom + pad).max(1) as u32;
        let mut rgba = vec![0u8; width as usize * height as usize * 4];
        for (image, x, y) in placed {
            blit_glyph(&mut rgba, width, height, &image, x + shift_x, y);
        }
        SubtitleBitmap { width, height, rgba }
    }
}
