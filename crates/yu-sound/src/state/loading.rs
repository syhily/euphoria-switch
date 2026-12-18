use super::*;
impl SoundState {
    pub fn apply_sound(&mut self, cmd: &SoundCommand) {
        let Some(norm) = crate::path::normalize(&cmd.id) else {
            self.report(error::recoverable(
                code::LAYER_INVALID_ID,
                format!(
                    "SOUND[ID] contains spaces and path characters: official normalization returns -1; the whole command is not applied ({})",
                    display(&cmd.id)
                ),
            ));
            return;
        };
        let key = norm.key;

        let file_present = cmd.file_present || cmd.file.is_some();

        let mut layer = match self.layers.remove(&key) {
            Some(layer) => layer,
            None => {
                let create = match (file_present, norm.trailing_slash) {
                    (true, false) => Some(false),
                    (false, true) => Some(true),
                    (true, true) => {
                        self.report(error::recoverable(
                            code::LAYER_INVALID_ID,
                            format!(
                                "SOUND[ID] ends with `/` and carries FILE: official returns an error (0x18bac); the command is not applied ({})",
                                display(&cmd.id)
                            ),
                        ));
                        return;
                    }
                    (false, false) => None,
                };
                let Some(container) = create else {
                    return;
                };
                if !self.parent_exists(&key) {
                    self.report(error::recoverable(
                        code::LAYER_MISSING,
                        format!(
                            "SOUND[ID]'s parent layer does not exist: official does not create intermediate nodes (0x18786); the command is not applied ({})",
                            display(&cmd.id)
                        ),
                    ));
                    return;
                }
                if container {
                    Layer::container()
                } else {
                    Layer::new()
                }
            }
        };

        let same_file_reuse = cmd.file.as_ref().is_some_and(|file| {
            layer.file_arg == *file
                && !layer.resolved.is_empty()
                && layer.meta.is_some()
                && layer.stream.borrow().is_some()
        });
        if let Some(file) = &cmd.file {
            if same_file_reuse {
                reset_for_load(&mut layer);
            } else if self.load_file(&mut layer, file) == LoadOutcome::NotFound {
                self.layers.insert(key, layer);
                return;
            }
        }

        if let Some(e) = cmd.e {
            layer.enabled = e != 0;
        }

        if let Some(v) = cmd.volume {
            if !(0..=256).contains(&v) {
                self.report(error::recoverable(
                    code::ARG_RANGE,
                    format!(
                        "SOUND[VOLUME={v}] out of range (0..256); clamped per engine semantics"
                    ),
                ));
            }
            let target = v.clamp(0, 256);
            layer.volume_target = target;
            if cmd.play.is_some() {
                layer.fade_ms = cmd.fade.unwrap_or(0).max(0);
            } else {
                layer.volume_current = target;
                if layer.state == PlayState::Playing {
                    layer.state = PlayState::Steady;
                    layer.fade = Fade::none();
                } else if layer.state != PlayState::FadingOut {
                    layer.fade = Fade::none();
                }
            }
        }

        if let Some(p) = cmd.pan {
            if !(0..=512).contains(&p) {
                self.report(error::recoverable(
                    code::ARG_RANGE,
                    format!(
                        "SOUND[PAN={p}] out of range (0..512); the engine restores the default 256"
                    ),
                ));
                layer.pan = 256;
            } else {
                layer.pan = p;
            }
        }
        if let Some(p) = cmd.pitch {
            if !(0..=512).contains(&p) {
                self.report(error::recoverable(
                    code::ARG_RANGE,
                    format!("SOUND[PITCH={p}] out of range (0..512); the engine restores the default 256"),
                ));
                layer.pitch = 256;
            } else {
                layer.pitch = p;
            }
        }

        if let Some(l) = cmd.loop_ {
            if l < 0 {
                self.report(error::recoverable(
                    code::ARG_RANGE,
                    format!("SOUND[LOOP={l}] < 0; not evidenced; treated as 0 (infinite)"),
                ));
                layer.loop_setting = 0;
            } else {
                layer.loop_setting = l;
            }
            layer.loop_count = 0;
        }

        if let Some(s) = cmd.start {
            layer.start_ms = normalize_start(s, layer.total_ms);
        }
        if let Some(r) = cmd.restart {
            layer.restart_ms = normalize_start(r, layer.total_ms);
        }
        if let Some(e) = cmd.end {
            layer.end_ms = if e > layer.total_ms {
                layer.total_ms
            } else {
                e
            };
        }

        if let Some(play) = cmd.play {
            let fade = cmd.fade.unwrap_or(0).max(0);
            layer.fade_ms = fade;
            if play != 0 {
                start_play(&mut layer, fade);
            } else {
                stop_play(&mut layer, fade);
            }
        }

        if let Some(p) = cmd.pause {
            layer.paused = p != 0;
        }

        if cmd.file.is_some() && cmd.play.is_none() && layer.stream.borrow().is_some() {
            layer.state = PlayState::Loaded;
        }
        let should_prefetch = layer.state.audible() && !layer.paused;
        let position = layer.position_ms;

        if should_prefetch && !self.async_decode {
            self.tick_decode_us = self
                .tick_decode_us
                .saturating_add(prefetch_stream(&layer, position));
        }
        self.layers.insert(key, layer);
    }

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
                let stream =
                    Stream::ogg(resolved, bytes, &header, Arc::clone(&self.stream_counters));

                self.tick_decode_us = self.tick_decode_us.saturating_add(
                    u64::try_from(load_started.elapsed().as_micros()).unwrap_or(u64::MAX),
                );
                match stream {
                    Ok(stream) => install_stream(layer, stream),
                    Err(diag) => {
                        fail_load(layer, prev);
                        self.report(diag);
                    }
                }
            }
            Ok(_) => {
                self.tick_decode_us = self.tick_decode_us.saturating_add(
                    u64::try_from(load_started.elapsed().as_micros()).unwrap_or(u64::MAX),
                );

                self.decode_whole(layer, resolved, bytes, prev);
            }
            Err(diag) => {
                self.tick_decode_us = self.tick_decode_us.saturating_add(
                    u64::try_from(load_started.elapsed().as_micros()).unwrap_or(u64::MAX),
                );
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
            install_stream(
                layer,
                Stream::pcm(key, pcm, Arc::clone(&self.stream_counters)),
            );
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
                install_stream(
                    layer,
                    Stream::pcm(key, pcm, Arc::clone(&self.stream_counters)),
                );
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
