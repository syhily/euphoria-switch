use crate::engine::Engine;
use crate::engine::options::MovieAudioDelta;
use crate::engine::options::Probe;
impl Engine {
    pub(crate) fn sync_movie_audio(&mut self) {
        let mut buf = std::mem::take(&mut self.movie_audio_buf);
        buf.clear();

        let audio_free = self
            .sound
            .as_ref()
            .and_then(|sound| sound.lock().ok().map(|state| state.movie_audio_free_frames()))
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
                        vm.movie_host_mut().map_or("none", |host| host.backend_label()),
                    )
                };

                let info = vm
                    .movie_host_mut()
                    .and_then(|host| host.take_audio_limited(&mut buf, audio_free));
                let written = vm.movie_host_mut().and_then(|host| host.audio_written_pts());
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
                                    let resample = if src == out { "passthrough" } else { "resampled" };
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
