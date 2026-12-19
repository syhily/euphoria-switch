use std::sync::Arc;

use crate::state::DecodeStats;
use crate::state::PREWARMED_STREAM_CAP;
use crate::state::SoundState;
use crate::state::layer::Layer;
use crate::state::load_file::LoadOutcome;
use crate::state::prefetch_stream;
use crate::stream::Stream;

impl SoundState {
    pub fn take_decode_stats(&mut self) -> DecodeStats {
        let yu_sound_stream_snapshot = self.stream_counters.take();
        let stats = DecodeStats {
            full_decodes: self.full_decodes,
            decode_us: yu_sound_stream_snapshot.decode_us,
            tick_decode_us: self.tick_decode_us,
            decoded_frames: yu_sound_stream_snapshot.decoded_frames,
            seeks: yu_sound_stream_snapshot.seeks,
            seek_us: yu_sound_stream_snapshot.seek_us,
            slow_seeks: yu_sound_stream_snapshot.slow_seeks,
            underruns: yu_sound_stream_snapshot.underruns,
            decode_errors: yu_sound_stream_snapshot.decode_errors,
        };
        self.full_decodes = 0;
        self.tick_decode_us = 0;
        stats
    }

    pub fn pcm_cache_hits(&self) -> u64 {
        self.pcm_cache_hits
    }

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

    pub fn install_prewarmed(&mut self, mut prewarmed: PrewarmedStream) {
        if !self.prewarmed_streams.contains_key(&prewarmed.resolved)
            && self.prewarmed_streams.len() >= PREWARMED_STREAM_CAP
        {
            return;
        }
        prewarmed.stream.rebind_counters(Arc::clone(&self.stream_counters));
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
