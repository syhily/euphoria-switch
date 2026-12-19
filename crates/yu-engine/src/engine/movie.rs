mod audio;
mod subtitles;

use crate::engine::Engine;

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
            let device_ms = self.audio.as_ref().map_or(0, |audio| u64::from(audio.latency_ms()));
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
            spare_frame = self.renderer.textures_mut().insert_rgba(MOVIE_KEY, width, height, rgba);
        }
        let geometry = vm.movie_state().geometry;
        let (win_w, win_h) = (self.viewport.width as f64, self.viewport.height as f64);
        let (movie_w, movie_h) = media.map_or((win_w, win_h), |(w, h)| (w as f64, h as f64));

        let sx = if geometry.sx > 0.0 { geometry.sx } else { movie_w };
        let sy = if geometry.sy > 0.0 { geometry.sy } else { movie_h };
        let width = (sx * win_w / movie_w.max(1.0)).round() as i64;
        let height = (sy * win_h / movie_h.max(1.0)).round() as i64;
        let rect = yu_gfx::RectI {
            x: geometry.x.round() as i64,
            y: geometry.y.round() as i64,
            width: width.max(1),
            height: height.max(1),
        };
        state.borrow_mut().set_movie_overlay(Some(yu_gfx::MovieOverlay {
            asset: MOVIE_KEY.to_vec(),
            rect,
        }));
        if let Some(spare) = spare_frame {
            if let Some(host) = vm.movie_host_mut() {
                host.recycle_frame_buffer(spare);
            }
        }
    }
}
