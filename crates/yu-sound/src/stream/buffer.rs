use std::time::Instant;

use crate::error;
use crate::error::code;
use crate::stream::Kind;
use crate::stream::Stream;
use crate::stream::display;

impl Stream {
    #[must_use]
    pub fn peek(&self, frame: u64, ch: usize) -> Option<i16> {
        let channels = usize::from(self.channels);
        if channels == 0 || ch >= channels || frame >= self.total_frames {
            return None;
        }
        match &self.kind {
            Kind::Pcm(pcm) => {
                let idx = (frame as usize).checked_mul(channels)?.checked_add(ch)?;
                pcm.samples.get(idx).copied()
            }

            Kind::Ogg { .. } | Kind::Opus { .. } => {
                if frame < self.window_start || frame >= self.window_end() {
                    return None;
                }
                let idx = (frame - self.window_start) as usize * channels + ch + self.window_read;
                self.window.get(idx).copied()
            }
        }
    }

    pub fn sample(&mut self, frame: u64, ch: usize) -> Option<i16> {
        if frame >= self.total_frames {
            return None;
        }
        if let Some(target) = self.pending_seek.take() {
            self.apply_seek(target);
        }
        match &self.kind {
            Kind::Pcm(pcm) => {
                let idx = (frame as usize)
                    .checked_mul(usize::from(self.channels))?
                    .checked_add(ch)?;
                pcm.samples.get(idx).copied()
            }
            Kind::Ogg { .. } | Kind::Opus { .. } => {
                if !self.ensure(frame) {
                    self.counters.add_underrun();
                    self.note_underrun(frame);
                    return None;
                }
                if frame < self.window_start {
                    self.counters.add_underrun();
                    self.note_underrun(frame);
                    return None;
                }
                let idx = (frame - self.window_start) as usize * usize::from(self.channels) + ch + self.window_read;
                self.window.get(idx).copied()
            }
        }
    }

    pub(crate) fn ensure(&mut self, frame: u64) -> bool {
        if !matches!(self.kind, Kind::Ogg { .. } | Kind::Opus { .. }) {
            return frame < self.total_frames;
        }
        while self.window_end() <= frame {
            if self.eof {
                if self.window_end() < self.total_frames {
                    let need = (frame + 1).min(self.total_frames) - self.window_end();
                    self.window
                        .resize(self.window.len() + need as usize * usize::from(self.channels), 0);
                    continue;
                }
                return false;
            }
            if !self.decode_next() {
                continue;
            }
        }
        true
    }

    pub(crate) fn decode_next(&mut self) -> bool {
        let channels = usize::from(self.channels);

        let window_end = self.window_end();
        let total_frames = self.total_frames;
        let started = Instant::now();
        match &mut self.kind {
            Kind::Pcm(_) => false,
            Kind::Ogg { reader, .. } => {
                let result = reader.read_dec_packet_itl();
                self.counters
                    .add_us(u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX));
                match result {
                    Ok(Some(packet)) => {
                        let room = total_frames.saturating_sub(window_end) as usize;
                        let frames = (packet.len() / channels.max(1)).min(room);
                        let take = frames * channels;
                        self.window.extend_from_slice(&packet[..take]);
                        self.counters.add_frames(frames as u64);
                        true
                    }
                    Ok(None) => {
                        self.eof = true;
                        false
                    }
                    Err(e) => {
                        self.error = Some(error::recoverable(
                            code::DECODE_FAILED,
                            format!("OGG decode failed ({}): {e}", display(&self.name)),
                        ));
                        self.counters.add_error();
                        self.eof = true;
                        false
                    }
                }
            }
            Kind::Opus {
                reader,
                decoder,
                trim,
                packet,
                block,
                ..
            } => {
                let result = reader.read_packet_into(packet);
                self.counters
                    .add_us(u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX));
                match result {
                    Ok(false) => {
                        self.eof = true;
                        false
                    }
                    Ok(true) => match decoder.decode_s16(&packet.data, opus_pure::MAX_PACKET_SAMPLES, block) {
                        Ok(n) => {
                            let audio = &block[trim.keep_range(packet, n * channels)];
                            let room = total_frames.saturating_sub(window_end) as usize;
                            let frames = (audio.len() / channels.max(1)).min(room);
                            let mut window = std::mem::take(&mut self.window);
                            window.extend_from_slice(&audio[..frames * channels]);
                            self.window = window;
                            self.counters.add_frames(frames as u64);
                            true
                        }
                        Err(e) => {
                            self.error = Some(error::recoverable(
                                code::DECODE_FAILED,
                                format!("Ogg Opus decode failed ({}): {e}", display(&self.name)),
                            ));
                            self.counters.add_error();
                            self.eof = true;
                            false
                        }
                    },
                    Err(e) => {
                        self.error = Some(error::recoverable(
                            code::DECODE_FAILED,
                            format!("Ogg Opus packet read failed ({}): {e}", display(&self.name)),
                        ));
                        self.counters.add_error();
                        self.eof = true;
                        false
                    }
                }
            }
        }
    }

    pub(crate) fn sample_pair(&mut self, frame0: u64, frame1: u64) -> Option<(i16, i16)> {
        if frame0 >= self.total_frames {
            return None;
        }
        if let Some(target) = self.pending_seek.take() {
            self.apply_seek(target);
        }
        match &self.kind {
            Kind::Pcm(pcm) => {
                let channels = usize::from(self.channels);
                let i0 = (frame0 as usize).checked_mul(channels)?;
                let i1 = (frame1 as usize).checked_mul(channels)?;
                Some((*pcm.samples.get(i0)?, *pcm.samples.get(i1)?))
            }
            Kind::Ogg { .. } | Kind::Opus { .. } => {
                if !self.ensure(frame1.max(frame0)) {
                    self.counters.add_underrun();
                    self.note_underrun(frame1.max(frame0));
                    return None;
                }
                let channels = usize::from(self.channels);
                let a = self.window_index(frame0, 0, channels);
                let b = self.window_index(frame1, 0, channels);
                match (a, b) {
                    (Some(a), Some(b)) => Some((a, b)),
                    _ => {
                        self.counters.add_underrun();
                        self.note_underrun(frame0);
                        None
                    }
                }
            }
        }
    }

    pub(crate) fn peek_pair(&self, frame0: u64, frame1: u64) -> Option<(i16, i16)> {
        self.peek_pair_ch(frame0, frame1, 0)
    }

    pub(crate) fn peek_pair_ch(&self, frame0: u64, frame1: u64, ch: usize) -> Option<(i16, i16)> {
        let channels = usize::from(self.channels);
        if channels == 0 || ch >= channels || frame0 >= self.total_frames {
            return None;
        }
        match &self.kind {
            Kind::Pcm(pcm) => {
                let i0 = (frame0 as usize).checked_mul(channels)?.checked_add(ch)?;
                let i1 = (frame1 as usize).checked_mul(channels)?.checked_add(ch)?;
                Some((*pcm.samples.get(i0)?, *pcm.samples.get(i1)?))
            }
            Kind::Ogg { .. } | Kind::Opus { .. } => {
                let a = self.window_index(frame0, ch, channels)?;
                let b = self.window_index(frame1, ch, channels)?;
                Some((a, b))
            }
        }
    }

    #[inline]
    fn window_index(&self, frame: u64, ch: usize, channels: usize) -> Option<i16> {
        if frame < self.window_start || frame >= self.window_end() {
            return None;
        }
        let idx = (frame - self.window_start) as usize * channels + ch + self.window_read;
        self.window.get(idx).copied()
    }
}
