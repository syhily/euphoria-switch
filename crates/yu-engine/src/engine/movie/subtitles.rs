use crate::engine::Engine;
use crate::engine::SUBTITLE_KEY;

impl Engine {
    pub(crate) fn sync_subtitles(&mut self, _now_ms: u64) {
        if !self.subtitles.subtitles_checked {
            self.subtitles.subtitles_checked = true;
            self.subtitles.subtitles = self
                .opts
                .subtitle_store
                .clone()
                .or_else(|| crate::subtitles::SubtitleStore::discover(self.project.root()));
        }
        if self.subtitles.subtitles.is_none() {
            return;
        }
        if self
            .audio
            .sound
            .as_ref()
            .is_some_and(|sound| yu_sound::SoundState::try_lock(sound).is_none())
        {
            return;
        }

        let Some((key, index, text)) = self.pick_subtitle_line() else {
            self.clear_subtitle_overlay();
            return;
        };
        if self
            .subtitles
            .subtitle_current
            .as_ref()
            .is_some_and(|(cur, idx)| *cur == key && *idx == index)
        {
            return;
        }

        if let Err(error) = self.draw_subtitle(&text) {
            if !self.subtitles.subtitle_raster_failed {
                self.subtitles.subtitle_raster_failed = true;
                log::warn!(
                    target: "yu-engine::subtitles",
                    "[subtitles] subtitle rasterization failed; later subtitles disabled: {error}"
                );
            }
            self.subtitles.subtitles = None;
            self.clear_subtitle_overlay();
            return;
        }
        self.subtitles.subtitle_current = Some((key, index));
    }

    fn pick_subtitle_line(&self) -> Option<(Vec<u8>, usize, String)> {
        let store = self.subtitles.subtitles.as_ref()?;
        let movie = self.vm.as_ref().map(|vm| vm.media.movie_state());
        if let Some(state) = movie
            && state.playing
            && let (Some(file), Some(clock)) = (state.file.as_deref(), self.movie_audio.last_movie_av_clock)
            && let Some(track) = store.track_for_key(file)
            && let Some((index, line)) = track.line_at(clock)
        {
            return Some((file.to_vec(), index, line.text.clone()));
        }
        let sound = self.audio.sound.as_ref()?.lock().ok()?;
        let mut candidates: Vec<(Vec<u8>, i64)> = sound
            .snapshot()
            .into_iter()
            .filter(|s| s.state.audible() && !s.paused && s.enabled)
            .filter(|s| store.voice_track_for_key(&s.file).is_some())
            .map(|s| (s.file, s.time_ms))
            .collect();
        candidates.sort();
        let (file, time_ms) = candidates.into_iter().next()?;
        let track = store.voice_track_for_key(&file)?;
        let (index, line) = track.line_at(u64::try_from(time_ms).unwrap_or(0))?;
        Some((file, index, line.text.clone()))
    }

    pub(crate) fn draw_subtitle(&mut self, text: &str) -> Result<(), String> {
        if self.subtitles.subtitle_raster.is_none() {
            let viewport_h = i64::from(self.render.viewport.height);
            self.subtitles.subtitle_raster = Some(crate::subtitles::SubtitleRasterizer::new(
                &self.opts.font_bytes,
                viewport_h,
            )?);
        }
        let bitmap = self
            .subtitles
            .subtitle_raster
            .as_mut()
            .expect("already initialized above")
            .render(text);

        let _ = self.render.renderer.textures_mut().insert_rgba_with_alpha_channel(
            SUBTITLE_KEY,
            bitmap.width,
            bitmap.height,
            bitmap.rgba,
        );

        let (win_w, win_h) = (
            i64::from(self.render.viewport.width),
            i64::from(self.render.viewport.height),
        );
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
        if self.subtitles.subtitle_current.take().is_some()
            && let Some(state) = &self.state
        {
            state.borrow_mut().set_subtitle_overlay(None);
        }
    }
}
