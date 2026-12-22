use crate::state::PREWARMED_STREAM_CAP;
use crate::state::SoundState;
use crate::state::layer::Layer;
use crate::state::load_file::LoadOutcome;
use crate::state::prefetch_stream;
use crate::stream::Stream;

impl SoundState {
    pub fn prewarm_file(&mut self, file: &[u8]) -> Option<PrewarmedStream> {
        let mut layer = Layer::new();
        if self.load_file(&mut layer, file) != LoadOutcome::Loaded {
            return None;
        }
        if !layer
            .stream
            .borrow()
            .as_ref()
            .is_some_and(|stream| stream.is_windowed())
        {
            return None;
        }
        prefetch_stream(&layer, 0);
        let stream = layer.stream.replace(None)?;
        Some(PrewarmedStream {
            resolved: layer.resolved.clone(),
            stream: *stream,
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
    pub(super) stream: Stream,
}
