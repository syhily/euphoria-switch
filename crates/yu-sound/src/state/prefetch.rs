use std::sync::Arc;
use std::sync::Mutex;

use crate::error;
use crate::error::code;
use crate::state::PREWARMED_STREAM_CAP;
use crate::state::PlayState;
use crate::state::SoundState;
use crate::state::layer::Layer;
use crate::state::load_file::LoadOutcome;
use crate::state::prefetch_stream;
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

impl SoundState {
    pub fn prewarm_file(&mut self, file: &[u8]) -> Option<PrewarmedStream> {
        let mut layer = Layer::new();
        if self.load_file(&mut layer, file) != LoadOutcome::Loaded {
            return None;
        }
        let shared = Arc::clone(layer.stream.as_ref()?);
        if !Stream::lock(&shared).is_windowed() {
            return None;
        }
        prefetch_stream(&mut layer, 0);
        Some(PrewarmedStream {
            resolved: layer.resolved.clone(),
            stream: layer.stream.take()?,
        })
    }

    pub fn install_prewarmed(&mut self, prewarmed: PrewarmedStream) {
        if !self.prewarmed_streams.contains_key(&prewarmed.resolved)
            && self.prewarmed_streams.len() >= PREWARMED_STREAM_CAP
        {
            return;
        }
        self.prewarmed_streams.insert(prewarmed.resolved, prewarmed.stream);
    }

    #[must_use]
    pub fn prewarm_hits(&self) -> u64 {
        self.prewarm_hits
    }
}

pub struct PrewarmedStream {
    pub(super) resolved: Vec<u8>,
    pub(super) stream: Arc<Mutex<Stream>>,
}
