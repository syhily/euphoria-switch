use super::*;
impl Engine {
    pub fn movie_active(&self) -> bool {
        self.vm.as_ref().is_some_and(|vm| vm.movie_mode())
    }

    pub fn movie_backend_active(&mut self) -> &'static str {
        match self.vm.as_mut().and_then(|vm| vm.movie_host_mut()) {
            Some(host) => host.backend_label(),
            None => "none",
        }
    }

    pub(crate) fn movie_audible_clock_ms(&mut self, now_ms: u64, playing: bool) -> Option<u64> {
        if !playing {
            if let Some((pts, _, raw)) = self.movie_clock {
                self.movie_clock = Some((pts, now_ms, raw));
                return Some(pts.max(0.0) as u64);
            }
            return None;
        }
        let audio_track = self.movie_audio_track;
        let (raw_pts_ms, device_ms) = {
            let sound = self.sound.as_ref()?;
            let state = sound.lock().ok()?;
            let pts = state.movie_audio_audible_pts().map(|pts| pts * 1000.0);
            let device_ms = self
                .audio
                .as_ref()
                .map_or(0, |audio| u64::from(audio.latency_ms()));
            (pts, device_ms)
        };

        let Some(raw_pts_ms) = raw_pts_ms.or(if audio_track { Some(0.0) } else { None }) else {
            return None;
        };
        let measured = (raw_pts_ms - device_ms as f64).max(0.0);
        let Some((pts, at, _raw)) = self.movie_clock else {
            self.movie_clock = Some((measured, now_ms, raw_pts_ms));
            return Some(measured as u64);
        };
        let predicted = pts + now_ms.saturating_sub(at) as f64;
        let error = measured - predicted;
        let next = if error.abs() > 250.0 {
            measured
        } else {
            predicted + error * 0.05
        };
        self.movie_clock = Some((next, now_ms, raw_pts_ms));
        Some(next.max(0.0) as u64)
    }

    pub(crate) fn sync_movie_overlay(&mut self, now_ms: u64) {
        const MOVIE_KEY: &[u8] = b":movie/current";

        let state = self.state.clone();

        let playing = self.vm.as_ref().is_some_and(|vm| vm.movie_state().playing);
        let av_clock = self.movie_audible_clock_ms(now_ms, playing);
        self.last_movie_av_clock = av_clock;
        let Some(vm) = self.vm.as_mut() else {
            if let Some(state) = &state {
                state.borrow_mut().set_movie_overlay(None);
            }
            return;
        };
        if !vm.movie_mode() {
            if let Some(state) = &state {
                state.borrow_mut().set_movie_overlay(None);
            }
            return;
        }
        let want_pixels = state.is_some();
        let mut media = None;
        let mut pixels = None;
        if let Some(host) = vm.movie_host_mut() {
            media = host.media_size();
            host.set_av_clock(av_clock);

            if want_pixels {
                if let Some((width, height, rgba)) = host.take_frame(now_ms) {
                    pixels = Some((width, height, rgba));
                }
            } else {
                let _ = host.frame(now_ms);
            }
        }
        let Some(state) = state else {
            return;
        };

        let mut spare_frame = None;
        if let Some((width, height, rgba)) = pixels {
            spare_frame = self
                .renderer
                .textures_mut()
                .insert_rgba(MOVIE_KEY, width, height, rgba);
        }
        let geometry = vm.movie_state().geometry;
        let (win_w, win_h) = (self.viewport.width as f64, self.viewport.height as f64);
        let (movie_w, movie_h) = media.map_or((win_w, win_h), |(w, h)| (w as f64, h as f64));

        let sx = if geometry.sx > 0.0 {
            geometry.sx
        } else {
            movie_w
        };
        let sy = if geometry.sy > 0.0 {
            geometry.sy
        } else {
            movie_h
        };
        let width = (sx * win_w / movie_w.max(1.0)).round() as i64;
        let height = (sy * win_h / movie_h.max(1.0)).round() as i64;
        let rect = yu_gfx::RectI {
            x: geometry.x.round() as i64,
            y: geometry.y.round() as i64,
            width: width.max(1),
            height: height.max(1),
        };
        state
            .borrow_mut()
            .set_movie_overlay(Some(yu_gfx::MovieOverlay {
                asset: MOVIE_KEY.to_vec(),
                rect,
            }));
        if let Some(spare) = spare_frame {
            if let Some(host) = vm.movie_host_mut() {
                host.recycle_frame_buffer(spare);
            }
        }
    }

    pub(crate) fn sync_subtitles(&mut self, _now_ms: u64) {
        if !self.subtitles_checked {
            self.subtitles_checked = true;
            self.subtitles = crate::subtitles::SubtitleStore::discover_with_fallback(
                self.project.root(),
                self.project.patch_root(),
            );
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
                if let (Some(file), Some(clock)) = (state.file.as_deref(), self.last_movie_av_clock)
                {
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

        let _ = self.renderer.textures_mut().insert_rgba(
            SUBTITLE_KEY,
            bitmap.width,
            bitmap.height,
            bitmap.rgba,
        );

        let (win_w, win_h) = (
            i64::from(self.viewport.width),
            i64::from(self.viewport.height),
        );
        let margin = ((60 * win_h) / 806).max(8);
        let rect = yu_gfx::RectI {
            x: ((win_w - i64::from(bitmap.width)) / 2).max(0),
            y: (win_h - i64::from(bitmap.height) - margin).max(0),
            width: i64::from(bitmap.width),
            height: i64::from(bitmap.height),
        };
        if let Some(state) = &self.state {
            state
                .borrow_mut()
                .set_subtitle_overlay(Some(yu_gfx::SubtitleOverlay {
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

    pub(crate) fn sync_movie_audio(&mut self) {
        let mut buf = std::mem::take(&mut self.movie_audio_buf);
        buf.clear();

        let audio_free = self
            .sound
            .as_ref()
            .and_then(|sound| {
                sound
                    .lock()
                    .ok()
                    .map(|state| state.movie_audio_free_frames())
            })
            .unwrap_or(usize::MAX);
        let probe = {
            let Some(vm) = self.vm.as_mut() else {
                self.movie_audio_buf = buf;
                return;
            };
            if !vm.movie_mode() {
                None
            } else {
                let (playing, volume, file, backend) = {
                    let state = vm.movie_state();
                    (
                        state.playing,
                        state.volume,
                        state.file.clone(),
                        vm.movie_host_mut()
                            .map_or("none", |host| host.backend_label()),
                    )
                };

                let info = vm
                    .movie_host_mut()
                    .and_then(|host| host.take_audio_limited(&mut buf, audio_free));
                let written = vm
                    .movie_host_mut()
                    .and_then(|host| host.audio_written_pts());
                Some(Probe {
                    playing,
                    volume,
                    file,
                    backend,
                    info,
                    samples: buf.len(),
                    written,
                })
            }
        };

        match probe {
            None => {
                self.finish_movie_audio("movie ended");
                self.movie_clock = None;
            }
            Some(probe) => {
                let changed = match (self.movie_audio_file.as_deref(), probe.file.as_deref()) {
                    (Some(old), Some(new)) => old != new,
                    (None, None) => false,
                    _ => true,
                };
                if changed {
                    if self.movie_audio_file.is_some() {
                        self.finish_movie_audio("movie change");
                    }
                    self.movie_audio_file = probe.file.clone();
                    self.movie_audio_samples = 0;
                    self.movie_audio_track = false;
                    self.movie_audio_born = false;
                    self.movie_audio_rate_pending = false;
                    self.movie_audio_silent_ticks = 0;
                    self.movie_audio_silent_warned = false;
                    self.movie_clock = None;
                    if let Some(sound) = &self.sound {
                        let mut state = sound.lock().unwrap();
                        state.movie_audio_clear();
                        self.movie_audio_stats_base = state.movie_audio_stats();
                    }

                    log::warn!(
                        target: "yu-kernel",
                        "[movie] audio start backend={} file={} MOVIE[VOLUME]={} (0..256 ⇒ amplitude {:.0}%)",
                        probe.backend,
                        String::from_utf8_lossy(probe.file.as_deref().unwrap_or(b"?")),
                        probe.volume,
                        100.0 * yu_sound::mixer::volume_gain(probe.volume),
                    );
                }

                if probe.info.is_some() && probe.samples > 0 {
                    self.movie_audio_samples += probe.samples as u64;
                }
                if let Some(sound) = &self.sound {
                    let mut state = sound.lock().unwrap();

                    if let Some(info) = probe.info {
                        self.movie_audio_track = true;
                        state.movie_audio_set_playing(probe.playing);
                        state.movie_audio_set_volume(probe.volume);
                        if probe.samples > 0 {
                            state.movie_audio_push_with_pts(info, &buf, probe.written);
                            if !self.movie_audio_born {
                                let (src, out) = state.movie_audio_rates();
                                if out > 0 {
                                    self.movie_audio_born = true;
                                    let resample = if src == out {
                                        "passthrough"
                                    } else {
                                        "resampled"
                                    };
                                    log::warn!(
                                        target: "yu-kernel",
                                        "[movie] audio ready {}Hz {}ch → device {}Hz ({resample}, first chunk {} i16)",
                                        info.sample_rate,
                                        info.channels,
                                        out,
                                        probe.samples,
                                    );
                                } else if !self.movie_audio_rate_pending {
                                    self.movie_audio_rate_pending = true;
                                    log::warn!(
                                        target: "yu-kernel",
                                        "[movie] audio ready {}Hz {}ch (device rate pending the first mix callback)",
                                        info.sample_rate,
                                        info.channels,
                                    );
                                }
                            }
                        }
                    } else if !probe.playing {
                        state.movie_audio_set_playing(false);
                    }
                }

                if probe.playing && self.movie_audio_samples == 0 {
                    self.movie_audio_silent_ticks = self.movie_audio_silent_ticks.saturating_add(1);
                    if self.movie_audio_silent_ticks >= 120 && !self.movie_audio_silent_warned {
                        self.movie_audio_silent_warned = true;
                        log::warn!(
                            target: "yu-kernel",
                            "[movie] the movie is playing but delivered no audio samples (backend={}, track={}, {} ticks passed):\
                             the movie will be silent. If track=unavailable, check the [movie] track-probe/decoder lines;\
                             if backend=none, check the external/built-in selection logs",
                            probe.backend,
                            if probe.info.is_some() {
                                "selected but no data"
                            } else {
                                "unavailable"
                            },
                            self.movie_audio_silent_ticks,
                        );
                    }
                }
            }
        }
        self.movie_audio_buf = buf;
    }

    pub(crate) fn finish_movie_audio(&mut self, reason: &str) {
        if self.movie_audio_file.take().is_none() {
            return;
        }

        let (src_rate, out_rate) = self
            .sound
            .as_ref()
            .map(|sound| match sound.lock() {
                Ok(state) => state.movie_audio_rates(),
                Err(poisoned) => poisoned.into_inner().movie_audio_rates(),
            })
            .unwrap_or((0, 0));
        let ended = if let Some(sound) = &self.sound {
            let mut guard = match sound.lock() {
                Ok(guard) => guard,
                Err(poisoned) => poisoned.into_inner(),
            };
            let state = &mut *guard;
            let stats = state.movie_audio_stats();
            let base = self.movie_audio_stats_base;
            state.movie_audio_clear();
            Some(MovieAudioDelta {
                pushed: stats.pushed_frames.saturating_sub(base.pushed_frames),
                played: stats.played_frames.saturating_sub(base.played_frames),
                dropped: stats.dropped_frames.saturating_sub(base.dropped_frames),
                underrun: stats.underrun_frames.saturating_sub(base.underrun_frames),
            })
        } else {
            None
        };

        let frames = self.movie_audio_samples / 2;

        match (ended, frames > 0) {
            (Some(delta), true) => log::warn!(
                target: "yu-kernel",
                "[movie] audio end ({reason}): delivered {} frames, mix pushed={} played={} under={} drop={}, source={}Hz device={}Hz",
                frames,
                delta.pushed,
                delta.played,
                delta.underrun,
                delta.dropped,
                src_rate,
                out_rate,
            ),

            (None, true) => log::warn!(
                target: "yu-kernel",
                "[movie] audio end ({reason}): delivered {} frames (sound domain not mounted; no mix-side counters), source={}Hz device={}Hz",
                frames,
                src_rate,
                out_rate,
            ),

            _ => log::warn!(
                target: "yu-kernel",
                "[movie] audio end ({reason}): **no audio samples delivered at all** (this movie is silent);\
                 no data on the mix side (source={}Hz device={}Hz). Check the [movie] track-probe/decoder lines",
                src_rate,
                out_rate,
            ),
        }
        self.movie_audio_samples = 0;
        self.movie_audio_track = false;
        self.movie_audio_born = false;
        self.movie_audio_rate_pending = false;
        self.movie_audio_silent_ticks = 0;
        self.movie_audio_silent_warned = false;
    }

    #[must_use]
    pub fn movie_audio_stats(&self) -> Option<yu_sound::movie::MovieAudioStats> {
        self.sound
            .as_ref()
            .and_then(|sound| sound.lock().ok().map(|state| state.movie_audio_stats()))
    }
}
