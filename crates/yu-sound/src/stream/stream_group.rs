use super::*;
pub struct Stream {
    pub(crate) name: Vec<u8>,
    pub(crate) channels: u16,
    pub(crate) bits: u16,
    pub(crate) sample_rate: u32,
    pub(crate) codec: Codec,
    pub(crate) total_frames: u64,
    pub(crate) total_ms: i64,
    pub(crate) kind: Kind,

    pub(crate) window: Vec<i16>,

    pub(crate) window_read: usize,
    pub(crate) window_start: u64,
    pub(crate) eof: bool,
    pub(crate) pending_seek: Option<u64>,
    pub(crate) error: Option<Diag>,

    pub(crate) underrun_note: Option<String>,

    pub(crate) underrun_reported: bool,
    pub(crate) counters: Arc<StreamCounters>,
}

impl Stream {
    pub fn ogg(
        name: Vec<u8>,
        bytes: Vec<u8>,
        meta: &AudioMeta,
        counters: Arc<StreamCounters>,
    ) -> Result<Self, Diag> {
        let bytes: Arc<[u8]> = Arc::from(bytes.into_boxed_slice());
        let kind = if crate::meta::ogg_is_opus(&bytes) {
            let reader = OggOpusReader::new(Cursor::new(Arc::clone(&bytes))).map_err(|e| {
                error::recoverable(
                    code::DECODE_FAILED,
                    format!("Ogg Opus header parse failed ({}): {e}", display(&name)),
                )
            })?;
            let head = reader.head().clone();
            let channels = usize::from(head.channel_count);
            let decoder = head.decoder(48_000).map_err(|e| {
                error::recoverable(
                    code::DECODE_FAILED,
                    format!("Ogg Opus decoder init failed ({}): {e}", display(&name)),
                )
            })?;
            let trim = Trim::new(&head, 48_000, channels).map_err(|e| {
                error::recoverable(
                    code::DECODE_FAILED,
                    format!("Ogg Opus pre-skip parse failed ({}): {e}", display(&name)),
                )
            })?;
            Kind::Opus {
                reader,
                head,
                decoder,
                trim,
                packet: OggPacket::new(Vec::new(), -1, false),
                block: vec![0i16; opus_pure::MAX_PACKET_SAMPLES * channels],
            }
        } else {
            let reader = lewton::inside_ogg::OggStreamReader::new(Cursor::new(Arc::clone(&bytes)))
                .map_err(|e| {
                    error::recoverable(
                        code::DECODE_FAILED,
                        format!("OGG header parse failed ({}): {e}", display(&name)),
                    )
                })?;
            Kind::Ogg { bytes, reader }
        };
        Ok(Self {
            name,
            channels: meta.channels,
            bits: meta.bits,
            sample_rate: meta.sample_rate,
            codec: meta.codec,
            total_frames: meta.total_frames.unwrap_or(0),
            total_ms: meta.total_ms().unwrap_or(0),
            kind,
            window: Vec::new(),
            window_read: 0,
            window_start: 0,
            eof: false,
            pending_seek: None,
            error: None,
            underrun_note: None,
            underrun_reported: false,
            counters,
        })
    }

    pub fn pcm(name: Vec<u8>, pcm: Arc<Pcm>, counters: Arc<StreamCounters>) -> Self {
        let channels = pcm.channels;
        let bits = pcm.bits;
        let sample_rate = pcm.sample_rate;
        let codec = pcm.codec;
        let total_ms = pcm.total_ms();
        let total_frames = pcm.frames();
        Self {
            name,
            channels,
            bits,
            sample_rate,
            codec,
            total_frames,
            total_ms,
            kind: Kind::Pcm(pcm),
            window: Vec::new(),
            window_read: 0,
            window_start: 0,
            eof: false,
            pending_seek: None,
            error: None,
            underrun_note: None,
            underrun_reported: false,
            counters,
        }
    }

    pub fn channels(&self) -> u16 {
        self.channels
    }

    pub fn bits(&self) -> u16 {
        self.bits
    }

    pub fn sample_rate(&self) -> u32 {
        self.sample_rate
    }

    pub fn codec(&self) -> Codec {
        self.codec
    }

    pub fn total_frames(&self) -> u64 {
        self.total_frames
    }

    pub fn total_ms(&self) -> i64 {
        self.total_ms
    }

    pub fn take_error(&mut self) -> Option<Diag> {
        self.error.take()
    }

    pub(crate) fn rebind_counters(&mut self, counters: Arc<StreamCounters>) {
        self.counters = counters;
    }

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

            Kind::Ogg { .. } | Kind::Opus { .. } => {
                frame >= self.window_start && frame < self.window_end()
            }
        }
    }

    #[must_use]
    pub fn seek_pending(&self) -> bool {
        self.pending_seek.is_some()
    }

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
                let idx = (frame - self.window_start) as usize * usize::from(self.channels)
                    + ch
                    + self.window_read;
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
                    self.window.resize(
                        self.window.len() + need as usize * usize::from(self.channels),
                        0,
                    );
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
                    Ok(true) => {
                        match decoder.decode_s16(&packet.data, opus_pure::MAX_PACKET_SAMPLES, block)
                        {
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
                                    format!(
                                        "Ogg Opus decode failed ({}): {e}",
                                        display(&self.name)
                                    ),
                                ));
                                self.counters.add_error();
                                self.eof = true;
                                false
                            }
                        }
                    }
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

    pub(crate) fn apply_seek(&mut self, target: u64) {
        let target = target.min(self.total_frames);
        self.underrun_reported = false;
        let started = Instant::now();
        match &mut self.kind {
            Kind::Pcm(_) => {
                self.window_start = target;
            }
            Kind::Ogg { bytes, reader } => {
                let Ok(fresh) =
                    lewton::inside_ogg::OggStreamReader::new(Cursor::new(Arc::clone(bytes)))
                else {
                    self.error = Some(error::recoverable(
                        code::DECODE_FAILED,
                        format!("OGG reopen failed ({})", display(&self.name)),
                    ));
                    self.counters.add_error();
                    return;
                };
                *reader = fresh;
                self.window.clear();
                self.window_read = 0;
                self.window_start = 0;
                self.eof = false;

                while self.window_end() < target && !self.eof {
                    if !self.decode_next() && self.eof {
                        break;
                    }
                }
                if target > self.window_start {
                    let drop_frames = (target - self.window_start).min(self.window_frames());
                    let samples = drop_frames as usize * usize::from(self.channels);
                    self.window.drain(..samples);
                    self.window_start += drop_frames;
                }
            }
            Kind::Opus {
                reader,
                head,
                decoder,
                trim,
                ..
            } => {
                if let Err(e) = reader.rewind() {
                    self.error = Some(error::recoverable(
                        code::DECODE_FAILED,
                        format!("Ogg Opus fallback failed ({}): {e}", display(&self.name)),
                    ));
                    self.counters.add_error();
                    return;
                }
                if let Err(e) = decoder.reset_state() {
                    self.error = Some(error::recoverable(
                        code::DECODE_FAILED,
                        format!(
                            "Ogg Opus decoder reset failed ({}): {e}",
                            display(&self.name)
                        ),
                    ));
                    self.counters.add_error();
                    return;
                }
                match Trim::new(head, 48_000, usize::from(head.channel_count)) {
                    Ok(fresh) => *trim = fresh,
                    Err(e) => {
                        self.error = Some(error::recoverable(
                            code::DECODE_FAILED,
                            format!(
                                "Ogg Opus pre-skip rebuild failed ({}): {e}",
                                display(&self.name)
                            ),
                        ));
                        self.counters.add_error();
                        return;
                    }
                }
                self.window.clear();
                self.window_read = 0;
                self.window_start = 0;
                self.eof = false;
                while self.window_end() < target && !self.eof {
                    if !self.decode_next() && self.eof {
                        break;
                    }
                }
                if target > self.window_start {
                    let drop_frames = (target - self.window_start).min(self.window_frames());
                    let samples = drop_frames as usize * usize::from(self.channels);
                    self.window.drain(..samples);
                    self.window_start += drop_frames;
                }
            }
        }

        let us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.counters.add_seek(us);
    }
}
