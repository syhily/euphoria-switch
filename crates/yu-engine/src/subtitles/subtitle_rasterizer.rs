use super::*;

pub struct SubtitleRasterizer {
    pub(super) renderer: FontRenderer,
    pub(super) sy: u16,

    pub(super) line_gap: u16,
    pub(super) style: TextStyle,
}

impl SubtitleRasterizer {
    pub fn new(font_bytes: &[Vec<u8>], viewport_h: i64) -> Result<Self, String> {
        let Some(bytes) = font_bytes.first() else {
            return Err(
                "no host font bytes (not injected by the host); subtitles disabled".to_string(),
            );
        };
        let source = FontSource::from_bytes(bytes.clone(), FaceOrigin::Embedded)
            .map_err(|d| format!("font parse failed: {d}"))?;
        let face = source
            .default_face()
            .map_err(|d| format!("the font has no default face: {d}"))?;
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
        if renderer
            .render_glyph('永', &style, StylePolicy::Strict)
            .is_err()
        {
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
        let pad = self
            .style
            .outline
            .as_ref()
            .map_or(2, |o| i32::from(o.width) + 2);
        let line_step = i32::from(self.line_gap);

        let mut placed: Vec<(std::sync::Arc<yu_font::GlyphImage>, i32, i32)> = Vec::new();
        let mut max_width = 0i32;
        for (index, line) in text.split('\n').enumerate() {
            let baseline = pad + i32::from(self.sy) + index as i32 * line_step;
            let mut pen = pad;
            for ch in line.chars() {
                let Ok(image) = self
                    .renderer
                    .render_glyph(ch, &self.style, StylePolicy::Strict)
                else {
                    continue;
                };
                pen += image.advance / 256;
                placed.push((
                    std::sync::Arc::clone(&image),
                    pen + image.left,
                    baseline + image.top,
                ));
            }
            max_width = max_width.max(pen + pad);
        }
        let width = max_width.max(1) as u32;
        let height = (pad
            + i32::from(self.sy)
            + text.split('\n').count().saturating_sub(1) as i32 * line_step
            + pad)
            .max(1) as u32;
        let mut rgba = vec![0u8; width as usize * height as usize * 4];
        for (image, x, y) in placed {
            blit_glyph(&mut rgba, width, height, &image, x, y);
        }
        SubtitleBitmap {
            width,
            height,
            rgba,
        }
    }
}
