use crate::error;
use crate::error::code;
use crate::state::PlayState;
use crate::state::SoundState;
use crate::stream::LEAD_MS;

impl SoundState {
    pub fn prefetch_now(&mut self) {
        self.prefetch_layers();
    }

    pub(super) fn prefetch_layers(&mut self) {
        let started = std::time::Instant::now();
        for layer in self.layers.values() {
            if !layer.state.audible() || layer.paused {
                continue;
            }
            if let Some(stream) = layer.stream.borrow_mut().as_mut() {
                stream.prefetch(layer.position_ms, LEAD_MS);
            }
        }
        let us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.tick_decode_us = self.tick_decode_us.saturating_add(us);
    }

    pub(super) fn drain_stream_errors(&mut self) {
        let mut errors = Vec::new();
        for layer in self.layers.values_mut() {
            let mut note = None;
            let error = match layer.stream.get_mut().as_mut() {
                Some(stream) => {
                    note = stream.take_underrun_note();
                    stream.take_error()
                }
                None => None,
            };
            if let Some(note) = note {
                errors.push(error::info(
                    code::STREAM_UNDERRUN,
                    format!("sound window underrun (on-demand decoding did not cover the play cursor): {note}"),
                ));
            }
            if let Some(diag) = error {
                layer.stream.replace(None);
                layer.end_ms = 0;
                layer.set_position(0);
                layer.state = PlayState::Stopped;
                errors.push(diag);
            }
        }
        for diag in errors {
            self.report(diag);
        }
    }
}
