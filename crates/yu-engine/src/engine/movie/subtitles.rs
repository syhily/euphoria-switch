use crate::engine::Engine;
use crate::engine::SUBTITLE_KEY;
impl Engine {
    pub(crate) fn sync_subtitles(&mut self, _now_ms: u64) {
        if !self.subtitles_checked {
            self.subtitles_checked = true;
            self.subtitles =
                crate::subtitles::SubtitleStore::discover_with_fallback(self.project.root(), self.project.patch_root());
        }
        if self.subtitles.is_none() {
            return;
        }

        let Some((file, clock_ms)) = self.pick_subtitle_track() else {
            self.clear_subtitle_overlay();
            return;
        };
        let hit = self
            .subtitles
            .as_ref()
            .and_then(|store| store.track_for_key(&file))
            .and_then(|track| track.line_at(clock_ms))
            .map(|(index, line)| (index, line.text.clone()));
        let Some((index, text)) = hit else {
            self.clear_subtitle_overlay();
            return;
        };
        if self
            .subtitle_current
            .as_ref()
            .is_some_and(|(key, idx)| *key == file && *idx == index)
        {
            return;
        }

        if let Err(error) = self.draw_subtitle(&text) {
            if !self.subtitle_raster_failed {
                self.subtitle_raster_failed = true;
                log::warn!(
                    target: "yu-engine::subtitles",
                    "[subtitles] subtitle rasterization failed; later subtitles disabled: {error}"
                );
            }
            self.subtitles = None;
            self.clear_subtitle_overlay();
            return;
        }
        self.subtitle_current = Some((file, index));
    }

    pub(crate) fn pick_subtitle_track(&self) -> Option<(Vec<u8>, u64)> {
        let store = self.subtitles.as_ref()?;
        let movie = self.vm.as_ref().map(|vm| vm.movie_state());
        if let Some(state) = movie {
            if state.playing {
                if let (Some(file), Some(clock)) = (state.file.as_deref(), self.last_movie_av_clock) {
                    if store.track_for_key(file).is_some() {
                        return Some((file.to_vec(), clock));
                    }
                }
            }
        }
        let sound = self.sound.as_ref()?.lock().ok()?;
        let mut candidates: Vec<(Vec<u8>, i64)> = sound
            .snapshot()
            .into_iter()
            .filter(|s| s.state.audible() && !s.paused && s.enabled)
            .filter(|s| store.track_for_key(&s.file).is_some())
            .map(|s| (s.file, s.time_ms))
            .collect();
        candidates.sort();
        candidates
            .into_iter()
            .next()
            .map(|(file, time_ms)| (file, u64::try_from(time_ms).unwrap_or(0)))
    }

    pub(crate) fn draw_subtitle(&mut self, text: &str) -> Result<(), String> {
        if self.subtitle_raster.is_none() {
            let viewport_h = i64::from(self.viewport.height);
            self.subtitle_raster = Some(crate::subtitles::SubtitleRasterizer::new(
                &self.opts.font_bytes,
                viewport_h,
            )?);
        }
        let bitmap = self
            .subtitle_raster
            .as_mut()
            .expect("already initialized above")
            .render(text);

        let _ = self
            .renderer
            .textures_mut()
            .insert_rgba(SUBTITLE_KEY, bitmap.width, bitmap.height, bitmap.rgba);

        let (win_w, win_h) = (i64::from(self.viewport.width), i64::from(self.viewport.height));
        let margin = ((60 * win_h) / 806).max(8);
        let rect = yu_gfx::RectI {
            x: ((win_w - i64::from(bitmap.width)) / 2).max(0),
            y: (win_h - i64::from(bitmap.height) - margin).max(0),
            width: i64::from(bitmap.width),
            height: i64::from(bitmap.height),
        };
        if let Some(state) = &self.state {
            state.borrow_mut().set_subtitle_overlay(Some(yu_gfx::SubtitleOverlay {
                asset: SUBTITLE_KEY.to_vec(),
                rect,
            }));
        }
        Ok(())
    }

    pub(crate) fn clear_subtitle_overlay(&mut self) {
        if self.subtitle_current.take().is_some() {
            if let Some(state) = &self.state {
                state.borrow_mut().set_subtitle_overlay(None);
            }
        }
    }
}
