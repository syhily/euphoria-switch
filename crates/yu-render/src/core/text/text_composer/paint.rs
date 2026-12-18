use super::*;

impl TextComposer {
    pub(crate) fn paint_one(
        &mut self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        draw: &TextDraw,
        stats: &mut TextPaintStats,
    ) {
        if text_trace() {
            log::warn!(
                target: "yu-render",
                "[texttrace] bytes={:?} color={:06X} color2={:?} grad={} set={} mode={} anti={} sx={} sy={} bold={} at=({},{})",
                String::from_utf8_lossy(&draw.bytes),
                draw.style.color & 0x00FF_FFFF,
                draw.style.color2.map(|c| c & 0x00FF_FFFF),
                draw.style.gradation,
                draw.set,
                draw.style.draw_mode,
                draw.style.antialias,
                draw.style.size_x,
                draw.style.size_y,
                draw.style.bold,
                draw.x,
                draw.y
            );
        }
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
            FaceFallback::Name(bytes) => stats.note(&format!(
                "text.font.name_fallback: {}",
                String::from_utf8_lossy(bytes)
            )),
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
        self.collect_glyphs_skipping_missing(draw)
            .and_then(|(items, missing)| {
                if missing > 0 {
                    Err(format!("text.glyph_missing: {missing}"))
                } else {
                    Ok(items)
                }
            })
    }

    pub(crate) fn is_skippable_glyph_error(reason: &str) -> bool {
        reason.contains("has no glyph in face")
            || reason.ends_with("font.glyph_missing")
            || reason.contains("no glyph")
    }

    pub fn collect_glyphs_skipping_missing(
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
        let (chars, invalid) = self.decode_display(draw.codec, &draw.bytes);
        if invalid > 0 {
            return Err("text.decode_invalid".to_string());
        }
        let mut pen_x = draw.x as i32;
        let baseline = draw.y as i32 + ascent;
        let renderer = self.renderer.as_mut().expect("ensured above");
        let mut out = Vec::new();
        let mut missing = 0usize;
        for ch in &chars {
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

    pub fn paint_draws(
        &mut self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        draws: &[TextDraw],
    ) -> TextPaintStats {
        let refs: Vec<&TextDraw> = draws.iter().collect();
        self.paint_draw_refs(dst, w, h, &refs)
    }

    pub fn paint_draws_assets(
        &mut self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        draws: &[TextDraw],
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
    ) -> TextPaintStats {
        let refs: Vec<&TextDraw> = draws.iter().collect();
        self.paint_draw_refs_assets(dst, w, h, &refs, images)
    }

    pub fn paint_draw_refs(
        &mut self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        draws: &[&TextDraw],
    ) -> TextPaintStats {
        self.paint_draw_refs_assets(dst, w, h, draws, &BTreeMap::new())
    }

    pub fn paint_draw_refs_assets(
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
                self.paint_image(dst, w, h, draw, image, images, &mut stats);
            } else {
                self.paint_one(dst, w, h, draw, &mut stats);
            }
        }
        stats
    }

    #[allow(clippy::too_many_arguments)]
    pub(crate) fn paint_image(
        &mut self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        draw: &TextDraw,
        image: &yu_gfx::TextImage,
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
        stats: &mut TextPaintStats,
    ) {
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
        let yu_gfx::SizeU32 {
            width: tw,
            height: th,
        } = glyph.size();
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

    pub fn paint_layout(
        &mut self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        layout: &TextLayoutFrame,
    ) -> TextPaintStats {
        self.paint_layout_with(dst, w, h, layout, None)
    }

    pub fn paint_layout_with(
        &mut self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        layout: &TextLayoutFrame,
        blend_override: Option<bool>,
    ) -> TextPaintStats {
        let visible = layout.glyphs.len();
        match self.paint_layout_range(dst, w, h, layout, blend_override, 0, visible) {
            Ok(stats) | Err(stats) => stats,
        }
    }

    pub(crate) fn paint_layout_range(
        &mut self,
        dst: &mut [u8],
        w: u32,
        h: u32,
        layout: &TextLayoutFrame,
        blend_override: Option<bool>,
        from: usize,
        to: usize,
    ) -> Result<TextPaintStats, TextPaintStats> {
        let mut stats = TextPaintStats::default();
        if w == 0 || h == 0 || dst.len() < (w as usize) * (h as usize) * 4 {
            return Err(stats);
        }
        if !self.ensure() {
            if let Some(why) = self.failure.clone() {
                stats.note(&format!("text.font_unavailable: {why}"));
            }
            return Err(stats);
        }
        if let Some(ms) = self.load_ms.take() {
            stats.note(&format!("text.font_init: {ms}ms"));
        }
        let base_style = &layout.style;

        let mut prepared: Vec<(FontStyle, i32)> = Vec::with_capacity(to.saturating_sub(from));
        let mut style_cache: Vec<((u16, u16, bool, bool), FontStyle, i32)> = Vec::new();
        let mut fallback_noted = false;
        for glyph in layout.glyphs.iter().take(to).skip(from) {
            let key = (
                glyph.width.max(0) as u16,
                glyph.height.max(0) as u16,
                glyph.style.antialias,
                glyph.style.bold,
            );
            if let Some((_, font_style, ascent)) =
                style_cache.iter().find(|(cached, _, _)| *cached == key)
            {
                prepared.push((font_style.clone(), *ascent));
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
                stats.note("text.font_missing");
                return Err(stats);
            };
            if !fallback_noted {
                match &fallback {
                    FaceFallback::None => {}
                    FaceFallback::Name(bytes) => stats.note(&format!(
                        "text.font.name_fallback: {}",
                        String::from_utf8_lossy(bytes)
                    )),
                }
                fallback_noted = true;
            }
            let Some(ascent) = self.ascent_px(font_style.face, sy) else {
                stats.note("text.metrics_unavailable");
                return Err(stats);
            };
            style_cache.push((key, font_style.clone(), ascent));
            prepared.push((font_style, ascent));
        }

        let decoded: Vec<Option<char>> = layout
            .glyphs
            .iter()
            .take(to)
            .skip(from)
            .map(|glyph| self.decode_display_char(glyph.codec, &glyph.bytes))
            .collect();
        let renderer = self.renderer.as_mut().expect("ensured above");
        for ((glyph, ch), (mut font_style, ascent)) in layout
            .glyphs
            .iter()
            .take(to)
            .skip(from)
            .zip(decoded)
            .zip(prepared)
        {
            let Some(ch) = ch else {
                stats.missing += 1;
                stats.note("text.decode_invalid");
                continue;
            };

            font_style.color = Rgb::from_rgb_u32(glyph.style.fg & 0x00ff_ffff);
            font_style.color2 = Rgb::from_rgb_u32(glyph.style.bg & 0x00ff_ffff);
            font_style.gradation = Gradation::from_script(i64::from(glyph.style.gradation))
                .unwrap_or(Gradation::Direction { octant: 1 });
            let blended = blend_override.unwrap_or(font_style.draw_mode == DrawMode::Blend);
            match renderer.render_glyph(ch, &font_style, StylePolicy::Reference) {
                Ok(image) => {
                    let gx = glyph.x as i32 + image.left;
                    let gy = glyph.y as i32 + ascent + image.top;
                    image.draw_onto(dst, w, h, gx, gy, blended);
                    touch_rect(
                        &mut stats.dirty,
                        gx,
                        gy,
                        image.width as i32,
                        image.height as i32,
                        w,
                        h,
                    );
                    stats.glyphs += 1;
                }
                Err(diag) => {
                    stats.missing += 1;
                    stats.note(&format!("text.glyph_missing: {}", diag.code));
                }
            }
        }
        stats.draws = layout.chars;

        if text_trace() {
            eprintln!(
                "[layouttrace] from={} to={} chars={} drawn={} missing={} origin=({},{})",
                from,
                to,
                layout.chars,
                stats.glyphs,
                stats.missing,
                layout.origin.0,
                layout.origin.1
            );
            for (i, g) in layout.glyphs.iter().enumerate().take(to).skip(from) {
                eprintln!(
                    "[glyphtrace] i={i} bytes={:?} x={} y={} fg={:06X} bg={:06X} grad={} sx={} sy={} aa={} bold={} mode={}",
                    String::from_utf8_lossy(&g.bytes),
                    g.x,
                    g.y,
                    g.style.fg & 0x00FF_FFFF,
                    g.style.bg & 0x00FF_FFFF,
                    g.style.gradation,
                    g.width,
                    g.height,
                    g.style.antialias,
                    g.style.bold,
                    g.draw_mode
                );
            }
        }
        Ok(stats)
    }
}
