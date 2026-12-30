use std::sync::Arc;

use crate::error;
use crate::error::code;
use crate::state::PlayState;
use crate::state::SoundState;
use crate::stream::LEAD_MS;
use crate::stream::Stream;

impl SoundState {
    pub(super) fn prefetch_layers(&mut self) {
        for layer in self.layers.values_mut() {
            if !layer.state.audible() || layer.paused {
                continue;
            }
            let Some(shared) = layer.stream.as_ref().map(Arc::clone) else {
                continue;
            };
            let mut stream = Stream::lock(&shared);
            layer.deliver_pending_seek(&mut stream);
            stream.prefetch(layer.position_ms, LEAD_MS);
        }
    }

    pub(crate) fn drain_stream_errors(&mut self) {
        let mut errors = Vec::new();
        for layer in self.layers.values_mut() {
            let Some(shared) = layer.stream.as_ref() else {
                continue;
            };
            let Some(mut stream) = Stream::try_lock(shared) else {
                continue;
            };
            let note = stream.take_underrun_note();
            let error = stream.take_error();
            drop(stream);
            if let Some(note) = note {
                errors.push(error::info(
                    code::STREAM_UNDERRUN,
                    format!("sound window underrun (on-demand decoding did not cover the play cursor): {note}"),
                ));
            }
            if let Some(diag) = error {
                layer.stream = None;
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
