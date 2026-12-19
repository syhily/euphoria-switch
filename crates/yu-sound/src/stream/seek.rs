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
            Kind::Ogg { bytes, reader } => {
                let Ok(fresh) = lewton::inside_ogg::OggStreamReader::new(Cursor::new(Arc::clone(bytes))) else {
                    self.error = Some(error::recoverable(
                        code::DECODE_FAILED,
                        format!("OGG reopen failed ({})", display(&self.name)),
                    ));
                    self.counters.add_error();
                    return;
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
}
