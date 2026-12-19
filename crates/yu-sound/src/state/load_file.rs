use std::sync::Arc;

use crate::decode::Codec;
use crate::decode::Pcm;
use crate::decode::decode;
use crate::error;
use crate::error::code;
use crate::meta;
use crate::path::load_candidates;
use crate::state::Fade;
use crate::state::PCM_CACHE_CAP;
use crate::state::PlayState;
use crate::state::RESOLVE_CACHE_CAP;
use crate::state::SoundState;
use crate::state::display;
use crate::state::layer::FileType;
use crate::state::layer::Layer;
use crate::state::query::SoundMeta;
use crate::state::reset_for_load;
use crate::stream::Stream;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum LoadOutcome {
    NotFound,

    Loaded,
}

impl SoundState {
    pub fn load_file(&mut self, layer: &mut Layer, file: &[u8]) -> LoadOutcome {
        let cached = self.resolve_cache.get(file).cloned();
        let mut found: Option<(Vec<u8>, Vec<u8>)> = None;
        let mut probed: Option<Vec<Vec<u8>>> = None;
        let mut probe = false;
        match cached {
            Some(Some(name)) => {
                self.resolve_cache_hits = self.resolve_cache_hits.saturating_add(1);
                match self.loader.load(&name) {
                    Ok(Some(bytes)) => found = Some((name, bytes)),
                    _ => {
                        self.resolve_cache.remove(file);
                        probe = true;
                    }
                }
            }
            Some(None) => {
                self.resolve_cache_hits = self.resolve_cache_hits.saturating_add(1);
            }
            None => probe = true,
        }
        if probe {
            let candidates = load_candidates(file, self.probe_opus);
            for name in &candidates {
                match self.loader.load(name) {
                    Ok(Some(bytes)) => {
                        found = Some((name.clone(), bytes));
                        break;
                    }
                    Ok(None) => {}
                    Err(d) => {
                        self.report(d);
                    }
                }
            }

            if self.resolve_cache.len() >= RESOLVE_CACHE_CAP {
                self.resolve_cache.clear();
            }
            self.resolve_cache
                .insert(file.to_vec(), found.as_ref().map(|(name, _)| name.clone()));
            probed = Some(candidates);
        }
        let Some((resolved, bytes)) = found else {
            let candidates = probed.unwrap_or_else(|| load_candidates(file, self.probe_opus));

            if layer.state != PlayState::Stopped {
                layer.file_arg.clear();
                layer.resolved.clear();
                layer.stream.replace(None);
                layer.start_ms = 0;
                layer.restart_ms = 0;
                layer.fade = Fade::none();
                layer.state = PlayState::Stopped;
            }

            let tried = candidates
                .iter()
                .map(|candidate| display(candidate))
                .collect::<Vec<_>>()
                .join(", ");
            self.report(error::verbose(
                code::FILE_MISSING,
                format!("SOUND file not found: {} (tried: {tried})", display(file)),
            ));
            return LoadOutcome::NotFound;
        };

        if let Some(stream) = self.prewarmed_streams.remove(&resolved) {
            self.prewarm_hits = self.prewarm_hits.saturating_add(1);
            reset_for_load(layer);
            layer.stream.replace(None);
            layer.file_arg = resolved.clone();
            layer.resolved = resolved;
            install_stream(layer, stream);
            return LoadOutcome::Loaded;
        }

        let prev = (layer.meta.clone(), layer.total_ms);

        reset_for_load(layer);
        layer.stream.replace(None);
        layer.file_arg = resolved.clone();
        layer.resolved = resolved.clone();

        let load_started = std::time::Instant::now();
        let probe = meta::probe(&resolved, &bytes);
        match probe {
            Ok(header) if header.codec == Codec::Ogg && header.is_exact() => {
                let stream = Stream::ogg(resolved, bytes, &header, Arc::clone(&self.stream_counters));

                self.tick_decode_us = self
                    .tick_decode_us
                    .saturating_add(u64::try_from(load_started.elapsed().as_micros()).unwrap_or(u64::MAX));
                match stream {
                    Ok(stream) => install_stream(layer, stream),
                    Err(diag) => {
                        fail_load(layer, prev);
                        self.report(diag);
                    }
                }
            }
            Ok(_) => {
                self.tick_decode_us = self
                    .tick_decode_us
                    .saturating_add(u64::try_from(load_started.elapsed().as_micros()).unwrap_or(u64::MAX));

                self.decode_whole(layer, resolved, bytes, prev);
            }
            Err(diag) => {
                self.tick_decode_us = self
                    .tick_decode_us
                    .saturating_add(u64::try_from(load_started.elapsed().as_micros()).unwrap_or(u64::MAX));
                fail_load(layer, prev);
                self.report(diag);
            }
        }
        LoadOutcome::Loaded
    }

    pub(crate) fn decode_whole(
        &mut self,
        layer: &mut Layer,
        key: Vec<u8>,
        bytes: Vec<u8>,
        prev: (Option<SoundMeta>, i64),
    ) {
        if let Some(hit) = self.pcm_cache.get(&key) {
            let pcm = Arc::clone(hit);
            self.pcm_cache_hits = self.pcm_cache_hits.saturating_add(1);
            install_stream(layer, Stream::pcm(key, pcm, Arc::clone(&self.stream_counters)));
            return;
        }
        let started = std::time::Instant::now();
        match decode(&key, &bytes) {
            Ok(pcm) => {
                let us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
                self.stream_counters.add_us_direct(us);
                self.tick_decode_us = self.tick_decode_us.saturating_add(us);
                self.full_decodes = self.full_decodes.saturating_add(1);
                let pcm = Arc::new(pcm);
                self.cache_put(key.clone(), Arc::clone(&pcm));
                install_stream(layer, Stream::pcm(key, pcm, Arc::clone(&self.stream_counters)));
            }
            Err(diag) => {
                let us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
                self.stream_counters.add_us_direct(us);
                self.tick_decode_us = self.tick_decode_us.saturating_add(us);
                self.full_decodes = self.full_decodes.saturating_add(1);
                fail_load(layer, prev);
                self.report(diag);
            }
        }
    }

    pub(crate) fn cache_put(&mut self, key: Vec<u8>, pcm: Arc<Pcm>) {
        let bytes_len = pcm.samples.len() * std::mem::size_of::<i16>();
        if let Some(old) = self.pcm_cache.remove(&key) {
            self.pcm_cache_bytes = self
                .pcm_cache_bytes
                .saturating_sub(old.samples.len() * std::mem::size_of::<i16>());
        }
        if bytes_len > PCM_CACHE_CAP {
            return;
        }
        while self.pcm_cache_bytes + bytes_len > PCM_CACHE_CAP {
            let Some((_, old)) = self.pcm_cache.pop_first() else {
                break;
            };
            self.pcm_cache_bytes = self
                .pcm_cache_bytes
                .saturating_sub(old.samples.len() * std::mem::size_of::<i16>());
        }
        self.pcm_cache_bytes += bytes_len;
        self.pcm_cache.insert(key, pcm);
    }
}

fn install_stream(layer: &mut Layer, stream: Stream) {
    layer.meta = Some(SoundMeta {
        file_type: match stream.codec() {
            Codec::Ogg => FileType::Ogg,
            Codec::Wav | Codec::Acm => FileType::Wav,
        },
        codec: stream.codec(),
        channels: stream.channels(),
        bits: stream.bits(),
        sample_rate: stream.sample_rate(),
    });
    layer.total_ms = stream.total_ms();
    layer.end_ms = layer.total_ms;
    layer.set_position(0);
    layer.state = PlayState::Loaded;
    layer.stream.replace(Some(Box::new(stream)));
}

fn fail_load(layer: &mut Layer, prev: (Option<SoundMeta>, i64)) {
    layer.meta = prev.0;
    layer.total_ms = prev.1;
    layer.stream.replace(None);
    layer.end_ms = 0;
    layer.set_position(0);
    layer.state = PlayState::Stopped;
}
