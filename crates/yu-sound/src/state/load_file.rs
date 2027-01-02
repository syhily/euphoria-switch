use std::sync::Arc;
use std::sync::Mutex;

use crate::decode::Codec;
use crate::decode::Pcm;
use crate::decode::decode;
use crate::error;
use crate::error::code;
use crate::meta;
use crate::path::load_candidates;
use crate::state::Fade;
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
                layer.stream = None;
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
            layer.stream = None;
            layer.file_arg = resolved.clone();
            layer.resolved = resolved;
            install_stream(layer, stream);
            return LoadOutcome::Loaded;
        }

        let prev = (layer.meta.clone(), layer.total_ms);

        reset_for_load(layer);
        layer.stream = None;
        layer.file_arg = resolved.clone();
        layer.resolved = resolved.clone();

        let probe = meta::probe(&resolved, &bytes);
        match probe {
            Ok(header) if header.codec == Codec::Ogg && header.is_exact() => {
                let stream = Stream::ogg(resolved, bytes, &header);
                match stream {
                    Ok(stream) => install_stream(layer, Arc::new(Mutex::new(stream))),
                    Err(diag) => {
                        fail_load(layer, prev);
                        self.report(diag);
                    }
                }
            }
            Ok(_) => {
                self.decode_whole(layer, resolved, bytes, prev);
            }
            Err(diag) => {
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
            self.pcm_cache_hits = self.pcm_cache_hits.saturating_add(1);
            let pcm = Arc::clone(hit);
            install_stream(layer, Arc::new(Mutex::new(Stream::pcm(key, pcm))));
            return;
        }
        match decode(&key, &bytes) {
            Ok(pcm) => {
                self.pcm_decodes = self.pcm_decodes.saturating_add(1);
                let pcm = Arc::new(pcm);
                self.cache_put(key.clone(), Arc::clone(&pcm));
                install_stream(layer, Arc::new(Mutex::new(Stream::pcm(key, pcm))));
            }
            Err(diag) => {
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
        if bytes_len > self.pcm_cache_cap {
            return;
        }
        while self.pcm_cache_bytes + bytes_len > self.pcm_cache_cap {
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

fn install_stream(layer: &mut Layer, stream: Arc<Mutex<Stream>>) {
    let guard = Stream::lock(&stream);
    layer.meta = Some(SoundMeta {
        file_type: match guard.codec() {
            Codec::Ogg => FileType::Ogg,
            Codec::Wav | Codec::Acm => FileType::Wav,
        },
        codec: guard.codec(),
        channels: guard.channels(),
        bits: guard.bits(),
        sample_rate: guard.sample_rate(),
    });
    layer.total_ms = guard.total_ms();
    drop(guard);
    layer.end_ms = layer.total_ms;
    layer.stream = Some(stream);
    layer.set_position(0);
    layer.pending_seek_ms = None;
    layer.state = PlayState::Loaded;
}

fn fail_load(layer: &mut Layer, prev: (Option<SoundMeta>, i64)) {
    layer.meta = prev.0;
    layer.total_ms = prev.1;
    layer.stream = None;
    layer.end_ms = 0;
    layer.set_position(0);
    layer.state = PlayState::Stopped;
}
