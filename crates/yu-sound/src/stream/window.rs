use crate::stream::Kind;
use crate::stream::Stream;
impl Stream {
    pub(crate) fn is_windowed(&self) -> bool {
        matches!(self.kind, Kind::Ogg { .. } | Kind::Opus { .. })
    }

    pub fn take_underrun_note(&mut self) -> Option<String> {
        self.underrun_note.take()
    }

    pub(crate) fn note_underrun(&mut self, frame: u64) {
        if !self.underrun_reported && self.underrun_note.is_none() {
            self.underrun_reported = true;
            self.underrun_note = Some(format!(
                "frame={frame} window=[{},{}] total={} eof={} pending={:?}",
                self.window_start,
                self.window_end(),
                self.total_frames,
                self.eof,
                self.pending_seek
            ));
        }
    }

    pub(crate) fn frame_at(&self, ms: i64) -> u64 {
        if self.sample_rate == 0 {
            return 0;
        }
        let ms = ms.max(0) as u128;
        ((ms * u128::from(self.sample_rate)) / 1000) as u64
    }

    pub fn request_seek_ms(&mut self, ms: i64) {
        if !matches!(self.kind, Kind::Ogg { .. }) {
            return;
        }
        let target = self.frame_at(ms).min(self.total_frames);
        if self.window.is_empty() && self.window_start == 0 && !self.eof {
            return;
        }
        if target >= self.window_start && target < self.window_start + self.window_frames() {
            return;
        }
        self.pending_seek = Some(target);
    }

    pub(crate) fn window_frames(&self) -> u64 {
        if self.channels == 0 {
            0
        } else {
            (self.window.len().saturating_sub(self.window_read) / usize::from(self.channels)) as u64
        }
    }

    pub(crate) fn window_end(&self) -> u64 {
        self.window_start + self.window_frames()
    }

    pub fn prefetch(&mut self, playhead_ms: i64, lead_ms: i64) {
        if self.sample_rate == 0 {
            return;
        }

        if let Some(target) = self.pending_seek.take() {
            self.apply_seek(target);
        }
        let target = self.frame_at(playhead_ms.saturating_add(lead_ms));
        if target <= self.window_end() {
            return;
        }
        self.ensure(target);
    }

    pub fn discard_before(&mut self, frame: u64) {
        if !matches!(self.kind, Kind::Ogg { .. } | Kind::Opus { .. }) || self.channels == 0 {
            return;
        }
        let keep_from = frame.min(self.window_end());
        if keep_from <= self.window_start {
            return;
        }
        let drop = (keep_from - self.window_start) as usize;
        let samples = drop * usize::from(self.channels);
        let unread = self.window.len().saturating_sub(self.window_read);
        if samples >= unread {
            self.window.clear();
            self.window_read = 0;
        } else {
            self.window_read += samples;

            if let Some(compact) = self.compact_if_needed() {
                let _ = compact;
            }
        }
        self.window_start = keep_from;
    }

    pub(crate) fn compact_if_needed(&mut self) -> Option<()> {
        if self.window_read == 0 || self.window_read * 2 < self.window.len() {
            return None;
        }
        self.window.drain(..self.window_read);
        self.window_read = 0;
        Some(())
    }

    #[must_use]
    pub fn covers(&self, frame: u64) -> bool {
        match &self.kind {
            Kind::Pcm(_) => frame < self.total_frames,

            Kind::Ogg { .. } | Kind::Opus { .. } => frame >= self.window_start && frame < self.window_end(),
        }
    }

    #[must_use]
    pub fn seek_pending(&self) -> bool {
        self.pending_seek.is_some()
    }
}
