use super::*;
impl TextureStore {
    pub(crate) fn spawn_prefetch_worker(
        source: std::sync::Arc<dyn DataSource>,
        tuning: RenderTuning,
    ) -> std::io::Result<PrefetchWorker> {
        let (job_tx, job_rx) = std::sync::mpsc::channel::<PrefetchJob>();
        let (done_tx, done_rx) = std::sync::mpsc::channel::<PrefetchDone>();
        let handle = std::thread::Builder::new()
            .name("yu-asset-prefetch".to_string())
            .spawn(move || {
                while let Ok(job) = job_rx.recv() {
                    let outcome = match source.open(&job.lookup) {
                        Ok(bytes) => {
                            let result = std::panic::catch_unwind(|| decode_asset(&bytes, tuning))
                                .unwrap_or_else(|_| {
                                    Err("prefetch decode thread panicked".to_string())
                                });
                            PrefetchOutcome::Decoded(result, source_has_alpha_channel(&bytes))
                        }
                        Err(_) => PrefetchOutcome::ReadFailed,
                    };
                    if done_tx
                        .send(PrefetchDone {
                            key: job.key,
                            resolved: job.resolved,
                            outcome,
                        })
                        .is_err()
                    {
                        break;
                    }
                }
            })?;
        Ok(PrefetchWorker {
            jobs: Some(job_tx),
            done: done_rx,
            handle: Some(handle),
            pending: FxHashSet::default(),
        })
    }

    #[must_use]
    pub fn prefetch_enabled(&self) -> bool {
        self.prefetch.is_some()
    }

    pub fn set_prefetch_enabled(&mut self, enabled: bool) {
        if enabled == self.prefetch.is_some() {
            return;
        }
        if enabled {
            match Self::spawn_prefetch_worker(std::sync::Arc::clone(&self.source), self.tuning) {
                Ok(worker) => self.prefetch = Some(worker),
                Err(err) => log::warn!(
                    target: "yu-render",
                    "[asset] prefetch worker failed to start; staying fully synchronous: {err}"
                ),
            }
        } else {
            self.prefetch = None;
            self.prefetch_pool.clear();
            self.prefetch_bytes = 0;
        }
    }

    pub fn set_prefetch_budget_bytes(&mut self, bytes: usize) {
        self.prefetch_budget_bytes = bytes;
        self.evict_prefetch();
    }

    #[must_use]
    pub fn prefetch_stats(&self) -> (u64, u64, u64, usize, usize) {
        (
            self.prefetch_hits,
            self.prefetch_dropped,
            self.prefetch_errors,
            self.prefetch_bytes,
            self.prefetch.as_ref().map_or(0, |w| w.pending.len()),
        )
    }

    #[cfg(feature = "backend-wgpu")]
    pub(crate) fn prefetch_slots(&self) -> usize {
        self.prefetch.as_ref().map_or(0, |worker| {
            PREFETCH_MAX_PENDING.saturating_sub(worker.pending.len())
        })
    }

    pub fn prefetch_request(&mut self, keys: &[Vec<u8>]) -> u64 {
        if self.prefetch.is_none() {
            return 0;
        }
        self.drain_prefetch();
        let mut queued = 0u64;
        for key in keys {
            if self.prefetch_pool.contains_key(key) {
                continue;
            }
            if self.cache.get(key.as_slice()).is_some_and(|entry| {
                entry.cached.result.is_ok()
                    || entry
                        .cached
                        .result
                        .as_ref()
                        .is_err_and(|diag| diag.code != code::MISSING)
            }) {
                continue;
            }
            if self.frame_load_attempts.contains(key.as_slice()) {
                continue;
            }
            let Some(worker) = self.prefetch.as_ref() else {
                break;
            };
            if worker.pending.contains(key) {
                continue;
            }
            if worker.pending.len() >= PREFETCH_MAX_PENDING {
                break;
            }
            let (resolved, lookup) = match self.resolve_lookup(key) {
                Ok(value) => value,
                Err(_) => continue,
            };
            let Some(worker) = self.prefetch.as_mut() else {
                break;
            };
            let sent = worker.jobs.as_ref().is_some_and(|jobs| {
                jobs.send(PrefetchJob {
                    key: key.clone(),
                    resolved,
                    lookup,
                })
                .is_ok()
            });
            if sent {
                worker.pending.insert(key.clone());
                self.frame_load_attempts
                    .insert(std::rc::Rc::from(key.as_slice()));
                queued += 1;
            }
        }
        queued
    }

    pub fn drain_prefetch(&mut self) {
        if self.prefetch.is_none() {
            return;
        }
        let mut done = Vec::new();
        if let Some(worker) = self.prefetch.as_mut() {
            while let Ok(result) = worker.done.try_recv() {
                worker.pending.remove(&result.key);
                done.push(result);
            }
        }
        for result in done {
            match result.outcome {
                PrefetchOutcome::Decoded(Ok(texture), alpha_channel) => {
                    if self
                        .cache
                        .get(result.key.as_slice())
                        .is_some_and(|entry| entry.cached.result.is_ok())
                    {
                        self.prefetch_dropped += 1;
                        continue;
                    }
                    let bytes = texture.rgba.len();
                    if self.prefetch_budget_bytes == 0 || bytes > self.prefetch_budget_bytes {
                        self.prefetch_dropped += 1;
                        continue;
                    }
                    self.prefetch_clock = self.prefetch_clock.wrapping_add(1);
                    let entry = Prefetched {
                        tex: std::rc::Rc::new(texture),
                        resolved: result.resolved,
                        used: self.prefetch_clock,
                        alpha_channel,
                    };
                    if let Some(old) = self.prefetch_pool.insert(result.key, entry) {
                        self.prefetch_bytes =
                            self.prefetch_bytes.saturating_sub(old.tex.rgba.len());
                    }
                    self.prefetch_bytes = self.prefetch_bytes.saturating_add(bytes);
                    self.evict_prefetch();
                }

                PrefetchOutcome::Decoded(Err(_), _) => self.prefetch_errors += 1,
                PrefetchOutcome::ReadFailed => {}
            }
        }
    }

    pub(crate) fn evict_prefetch(&mut self) {
        while self.prefetch_bytes > self.prefetch_budget_bytes {
            let Some(key) = self
                .prefetch_pool
                .iter()
                .min_by(|(ka, a), (kb, b)| a.used.cmp(&b.used).then_with(|| ka.cmp(kb)))
                .map(|(key, _)| key.clone())
            else {
                break;
            };
            if let Some(entry) = self.prefetch_pool.remove(&key) {
                self.prefetch_bytes = self.prefetch_bytes.saturating_sub(entry.tex.rgba.len());
                self.prefetch_dropped += 1;
            }
        }
    }

    #[cfg(any(feature = "backend-wgpu", test))]
    pub fn try_promote_for_upload(&mut self, key: &[u8]) -> bool {
        if self.resident(key) {
            return true;
        }
        let Some(entry) = self.prefetch_pool.get(key) else {
            return false;
        };
        if self.budget_bytes != 0
            && entry.tex.rgba.len() > self.budget_bytes.saturating_sub(self.resident_bytes)
        {
            return false;
        }
        self.promote_prefetch(key)
    }

    #[cfg(feature = "backend-wgpu")]
    pub(crate) fn prefetch_pending(&self, key: &[u8]) -> bool {
        self.prefetch
            .as_ref()
            .is_some_and(|worker| worker.pending.contains(key))
    }

    pub(crate) fn promote_prefetch(&mut self, key: &[u8]) -> bool {
        let Some(entry) = self.prefetch_pool.remove(key) else {
            return false;
        };
        self.prefetch_bytes = self.prefetch_bytes.saturating_sub(entry.tex.rgba.len());
        self.decoded += 1;
        self.prefetch_hits += 1;
        let resolved: CacheKey = std::rc::Rc::from(entry.resolved.as_slice());
        self.set_alpha_channel(key, entry.alpha_channel);
        self.insert_cached(
            std::rc::Rc::from(key),
            Cached {
                resolved: Some(resolved),
                result: Ok(entry.tex),
            },
        );
        true
    }

    pub fn preload_parallel(&mut self, keys: &[Vec<u8>]) {
        self.drain_prefetch();
        for key in keys {
            if !self.cache.contains_key(key.as_slice()) {
                self.promote_prefetch(key);
            }
        }
        let mut jobs: Vec<(Vec<u8>, Vec<u8>, LookupKey)> = Vec::new();
        let mut seen = FxHashSet::default();
        for key in keys {
            if self.cache.contains_key(key.as_slice()) || !seen.insert(key.as_slice()) {
                continue;
            }
            match self.resolve_lookup(key) {
                Ok((candidate, lookup)) => {
                    jobs.push((key.clone(), candidate, lookup));
                }
                Err(cached) => {
                    self.insert_cached(std::rc::Rc::from(key.as_slice()), cached);
                }
            }
        }
        if jobs.is_empty() {
            return;
        }
        let started = std::time::Instant::now();
        let tuning = self.tuning;
        let source = std::sync::Arc::clone(&self.source);

        if jobs.len() == 1 {
            let (_, candidate, lookup) = &jobs[0];
            let outcome = match source.open(lookup) {
                Ok(bytes) => {
                    let has_alpha = source_has_alpha_channel(&bytes);
                    let result = std::panic::catch_unwind(|| decode_asset(&bytes, tuning))
                        .unwrap_or_else(|_| Err("PNG decode thread panicked".to_string()));
                    Ok((bytes.len(), has_alpha, result))
                }
                Err(diag) => Err(diag),
            };
            let elapsed_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
            self.decode_us = self.decode_us.saturating_add(elapsed_us);
            match outcome {
                Ok((read_bytes, has_alpha, result)) => {
                    if tuning.asset_timing {
                        log::warn!(
                            target: "yu-render",
                            "[asset] preload keys=1 total={}us bytes={}",
                            elapsed_us,
                            read_bytes
                        );
                    }
                    self.store_preload_result(0, result, has_alpha, &jobs);
                }
                Err(diag) => {
                    let key = &jobs[0].0;
                    self.insert_cached(
                        std::rc::Rc::from(key.as_slice()),
                        Cached {
                            resolved: Some(std::rc::Rc::from(candidate.as_slice())),
                            result: Err(Diag::recoverable(code::MISSING, Boundary::Data)
                                .at_data(candidate.clone(), 0)
                                .with_detail(format!(
                                    "hit {} but reading failed: {}",
                                    display_bytes(candidate),
                                    diag.detail
                                ))),
                        },
                    );
                }
            }
            return;
        }

        let workers = std::thread::available_parallelism()
            .map(|n| n.get())
            .unwrap_or(3)
            .clamp(1, 8)
            .min(jobs.len());
        let job_list = jobs.as_slice();
        let next = std::sync::atomic::AtomicUsize::new(0);
        let mut decoded: Vec<(usize, Result<(usize, bool, Result<Texture, String>), Diag>)> =
            std::thread::scope(|scope| {
                let mut handles = Vec::new();
                for _ in 0..workers {
                    let source = std::sync::Arc::clone(&source);
                    let next = &next;
                    handles.push(scope.spawn(move || {
                        let mut rows = Vec::new();
                        loop {
                            let index = next.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
                            let Some((_, _, lookup)) = job_list.get(index) else {
                                break;
                            };
                            let outcome = match source.open(lookup) {
                                Ok(bytes) => {
                                    let len = bytes.len();
                                    let has_alpha = source_has_alpha_channel(&bytes);
                                    let result =
                                        std::panic::catch_unwind(|| decode_asset(&bytes, tuning))
                                            .unwrap_or_else(|_| {
                                                Err("PNG decode thread panicked".to_string())
                                            });
                                    Ok((len, has_alpha, result))
                                }
                                Err(diag) => Err(diag),
                            };
                            rows.push((index, outcome));
                        }
                        rows
                    }));
                }
                handles
                .into_iter()
                .flat_map(|handle| match handle.join() {
                    Ok(rows) => rows,
                    Err(_) => {
                        log::error!(
                            target: "yu-render",
                            "[asset] preload worker panic; affected assets fall back to lazy decode"
                        );
                        Vec::new()
                    }
                })
                .collect()
            });
        let elapsed_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
        self.decode_us = self.decode_us.saturating_add(elapsed_us);
        let mut read_bytes = 0usize;
        decoded.sort_unstable_by_key(|(index, _)| *index);
        for (index, outcome) in decoded {
            match outcome {
                Ok((bytes, has_alpha, result)) => {
                    read_bytes = read_bytes.saturating_add(bytes);
                    self.store_preload_result(index, result, has_alpha, &jobs);
                }
                Err(diag) => {
                    let (key, candidate, _) = &jobs[index];
                    self.insert_cached(
                        std::rc::Rc::from(key.as_slice()),
                        Cached {
                            resolved: Some(std::rc::Rc::from(candidate.as_slice())),
                            result: Err(Diag::recoverable(code::MISSING, Boundary::Data)
                                .at_data(candidate.clone(), 0)
                                .with_detail(format!(
                                    "hit {} but reading failed: {}",
                                    display_bytes(candidate),
                                    diag.detail
                                ))),
                        },
                    );
                }
            }
        }
        if tuning.asset_timing {
            log::warn!(
                target: "yu-render",
                "[asset] preload keys={} total={}us bytes={}",
                jobs.len(),
                elapsed_us,
                read_bytes
            );
        }
    }

    pub(crate) fn store_preload_result(
        &mut self,
        index: usize,
        result: Result<Texture, String>,
        has_alpha: bool,
        jobs: &[(Vec<u8>, Vec<u8>, LookupKey)],
    ) {
        let (key, candidate, _) = &jobs[index];
        let cached = match result {
            Ok(texture) => {
                self.decoded += 1;
                self.decode_bytes = self.decode_bytes.saturating_add(texture.rgba.len() as u64);
                self.set_alpha_channel(key, has_alpha);
                Cached {
                    resolved: Some(std::rc::Rc::from(candidate.as_slice())),
                    result: Ok(std::rc::Rc::new(texture)),
                }
            }
            Err(err) => Cached {
                resolved: Some(std::rc::Rc::from(candidate.as_slice())),
                result: Err(Diag::recoverable(code::DECODE, Boundary::Data)
                    .at_data(candidate.clone(), 0)
                    .with_detail(format!(
                        "hit {} but decoding failed: {err}",
                        display_bytes(candidate)
                    ))),
            },
        };
        self.insert_cached(std::rc::Rc::from(key.as_slice()), cached);
    }

    pub(crate) fn candidates(&self, key: &[u8]) -> Vec<(Vec<u8>, Option<ImageFormat>)> {
        let mut out = Vec::new();
        if has_extension(key, self.codec) {
            out.push((key.to_vec(), known_extension_format(key)));
        }
        for format in &self.probe_order {
            let Some(ext) = format.extension() else {
                continue;
            };
            let mut candidate = key.to_vec();
            candidate.extend_from_slice(ext.as_bytes());
            out.push((candidate, Some(*format)));
        }

        if !has_extension(key, self.codec)
            && !self
                .probe_order
                .iter()
                .any(|f| f.extension() == Some(".webp"))
        {
            let mut candidate = key.to_vec();
            candidate.extend_from_slice(b".webp");
            out.push((candidate, Some(ImageFormat::Webp)));
        }
        if out.is_empty() {
            out.push((key.to_vec(), None));
        }
        out
    }
}
