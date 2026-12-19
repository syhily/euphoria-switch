use std::io::Cursor;
use std::sync::Arc;
use std::time::Instant;

use opus_pure::Trim;

use crate::error;
use crate::error::code;
use crate::stream::Kind;
use crate::stream::Stream;
use crate::stream::display;

impl Stream {
    pub(crate) fn apply_seek(&mut self, target: u64) {
        let target = target.min(self.total_frames);
        self.underrun_reported = false;
        let started = Instant::now();
        match &mut self.kind {
            Kind::Pcm(_) => {
                self.window_start = target;
            }
            Kind::Ogg { .. } => {
                if !self.seek_ogg_vorbis_prewarmed(target) && !self.seek_ogg_sequential_from_start(target) {
                    return;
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
                        format!("Ogg Opus decoder reset failed ({}): {e}", display(&self.name)),
                    ));
                    self.counters.add_error();
                    return;
                }
                match Trim::new(head, 48_000, usize::from(head.channel_count)) {
                    Ok(fresh) => *trim = fresh,
                    Err(e) => {
                        self.error = Some(error::recoverable(
                            code::DECODE_FAILED,
                            format!("Ogg Opus pre-skip rebuild failed ({}): {e}", display(&self.name)),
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

    fn seek_ogg_vorbis_prewarmed(&mut self, target: u64) -> bool {
        const PREWARM_FRAMES: u64 = 96_000;
        if target < PREWARM_FRAMES || self.total_frames < PREWARM_FRAMES * 2 {
            return false;
        }
        let Kind::Ogg { reader, .. } = &mut self.kind else {
            return false;
        };
        let anchor = target - PREWARM_FRAMES;
        if reader.seek_absgp_pg(anchor).is_err() {
            return false;
        }
        self.window.clear();
        self.window_start = 0;
        self.window_read = 0;
        self.eof = false;
        let channels = usize::from(self.channels.max(1));

        let mut first_page_end: Option<u64> = None;
        while first_page_end.is_none() {
            if !append_packet_into(reader, &mut self.window) {
                return false;
            }
            if let Some(gp) = reader.get_last_absgp() {
                first_page_end = Some(gp);
            }
        }
        let Some(page_end_gp) = first_page_end else {
            return false;
        };
        let decoded_frames = (self.window.len() / channels) as u64;
        let base_gp = page_end_gp.saturating_sub(decoded_frames);
        self.window_start = base_gp;

        while self.window_start + (self.window.len() / channels) as u64 <= target {
            if !append_packet_into(reader, &mut self.window) {
                break;
            }
        }
        let end_gp = self.window_start + (self.window.len() / channels) as u64;
        if target < self.window_start || target > end_gp {
            return false;
        }
        let drop_frames = (target - self.window_start).min((self.window.len() / channels) as u64);
        let samples = (drop_frames as usize) * channels;
        if samples <= self.window.len() {
            self.window.drain(..samples);
            self.window_start += drop_frames;
        }
        true
    }

    fn seek_ogg_sequential_from_start(&mut self, target: u64) -> bool {
        let Kind::Ogg { bytes, reader } = &mut self.kind else {
            return false;
        };
        let Ok(fresh) = lewton::inside_ogg::OggStreamReader::new(Cursor::new(Arc::clone(bytes))) else {
            self.error = Some(error::recoverable(
                code::DECODE_FAILED,
                format!("OGG reopen failed ({})", display(&self.name)),
            ));
            self.counters.add_error();
            return false;
        };
        **reader = fresh;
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
            let samples = drop_frames as usize * usize::from(self.channels.max(1));
            if samples <= self.window.len() {
                self.window.drain(..samples);
            }
            self.window_start += drop_frames;
        }
        true
    }
}

fn append_packet_into(
    reader: &mut lewton::inside_ogg::OggStreamReader<Cursor<Arc<[u8]>>>,
    window: &mut Vec<i16>,
) -> bool {
    match reader.read_dec_packet_itl() {
        Ok(Some(packet)) => {
            window.extend_from_slice(&packet);
            true
        }
        _ => false,
    }
}
