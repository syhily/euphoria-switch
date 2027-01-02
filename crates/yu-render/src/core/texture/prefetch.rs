use std::time::Instant;

use yu_gfx::HoldKind;
use yu_vfs::DataSource;

use crate::core::texture::AssetResidency;
use crate::core::texture::Cached;
use crate::core::texture::MISSING;
use crate::core::texture::PREFETCH_MAX_PENDING;
use crate::core::texture::PREFETCH_WORKER_THREADS;
use crate::core::texture::PrefetchDone;
use crate::core::texture::PrefetchJob;
use crate::core::texture::PrefetchOutcome;
use crate::core::texture::PrefetchWorker;
use crate::core::texture::Prefetched;
use crate::core::texture::TextureStore;
use crate::core::texture::decode_asset;
use crate::core::texture::decode_dimensions;
use crate::core::texture::source_has_alpha_channel;
use crate::core::tuning::RenderTuning;

const HEADER_PROBE_BYTES: usize = 64;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrefetchStats {
    pub hits: u64,
    pub dropped: u64,
    pub yielded: u64,
    pub errors: u64,
    pub bytes: usize,
    pub pending: usize,
    pub in_flight_bytes: usize,
}

impl TextureStore {
    pub(crate) fn spawn_prefetch_worker(
        source: std::sync::Arc<dyn DataSource>,
        tuning: RenderTuning,
    ) -> std::io::Result<PrefetchWorker> {
        let threads = if cfg!(target_os = "horizon") {
            1
        } else {
            PREFETCH_WORKER_THREADS
        };
        let (done_tx, done_rx) = std::sync::mpsc::channel::<PrefetchDone>();
        let mut jobs_tx = Vec::new();
        let mut handles = Vec::new();
        for index in 0..threads {
            let (job_tx, job_rx) = std::sync::mpsc::channel::<PrefetchJob>();
            let source = std::sync::Arc::clone(&source);
            let done_tx = done_tx.clone();
            let handle = std::thread::Builder::new()
                .name(format!("yu-asset-prefetch-{index}"))
                .stack_size(1024 * 1024)
                .spawn(move || {
                    while let Ok(job) = job_rx.recv() {
                        let started = Instant::now();
                        let outcome = match source.open(&job.lookup) {
                            Ok(bytes) => {
                                let result = std::panic::catch_unwind(|| decode_asset(&bytes, tuning))
                                    .unwrap_or_else(|_| Err("prefetch decode thread panicked".to_string()));
                                PrefetchOutcome::Decoded(result, source_has_alpha_channel(&bytes))
                            }
                            Err(_) => PrefetchOutcome::ReadFailed,
                        };
                        let decode_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
                        if done_tx
                            .send(PrefetchDone {
                                key: job.key,
                                outcome,
                                decode_us,
                            })
                            .is_err()
                        {
                            break;
                        }
                    }
                })?;
            jobs_tx.push(job_tx);
            handles.push(handle);
        }
        drop(done_tx);
        Ok(PrefetchWorker {
            jobs: jobs_tx,
            done: done_rx,
            handles,
            next_worker: 0,
            pending: Default::default(),
        })
    }

    #[must_use]
    pub fn prefetch_enabled(&self) -> bool {
        self.prefetch.is_some()
    }

    #[must_use]
    pub fn prefetch_stats(&self) -> PrefetchStats {
        PrefetchStats {
            hits: self.prefetch_hits,
            dropped: self.prefetch_dropped,
            yielded: self.prefetch_yielded,
            errors: self.prefetch_errors,
            bytes: self.prefetch_bytes,
            pending: self.prefetch.as_ref().map_or(0, |w| w.pending.len()),
            in_flight_bytes: self.prefetch_in_flight_bytes(),
        }
    }

    pub fn set_prefetch_budget_bytes(&mut self, bytes: usize) {
        self.prefetch_budget_bytes = bytes;
        self.evict_prefetch();
    }

    pub fn asset_residency(&self) -> AssetResidency {
        let (mut exclusive_bytes, mut pinned_bytes) = (0usize, 0usize);
        for entry in self.cache.values() {
            if let Ok(pixels) = &entry.cached.result {
                if pixels.strong_count() == 1 {
                    exclusive_bytes = exclusive_bytes.saturating_add(entry.bytes);
                } else {
                    pinned_bytes = pinned_bytes.saturating_add(entry.bytes);
                }
            }
        }
        self.residency
            .snapshot(self.resident_bytes, exclusive_bytes, pinned_bytes, self.cache.len())
    }

    #[cfg(feature = "backend-wgpu")]
    pub(crate) fn prefetch_slots(&self) -> usize {
        self.prefetch
            .as_ref()
            .map_or(0, |worker| PREFETCH_MAX_PENDING.saturating_sub(worker.pending.len()))
    }

    fn in_flight_reserve(&mut self, key: &[u8], lookup: &yu_vfs::LookupKey) -> usize {
        if let Some(known) = self.residency.known_size(key) {
            return known;
        }
        let header = self
            .source
            .open_prefix(lookup, HEADER_PROBE_BYTES)
            .ok()
            .and_then(|bytes| decode_dimensions(&bytes))
            .map(|(width, height)| width as usize * height as usize * 4);
        if let Some(bytes) = header {
            self.prefetch_in_flight_reserve = bytes;
        }
        header.unwrap_or(self.prefetch_in_flight_reserve)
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
                entry.cached.result.is_ok() || entry.cached.result.as_ref().is_err_and(|diag| diag.code != MISSING)
            }) {
                continue;
            }
            if self.frame_load_attempts.contains(key.as_slice()) {
                continue;
            }
            let Some(worker) = self.prefetch.as_ref() else {
                break;
            };
            if worker.pending.contains_key(key) {
                continue;
            }
            if worker.pending.len() >= PREFETCH_MAX_PENDING {
                break;
            }
            let lookup = match self.resolve_lookup(key) {
                Ok(value) => value,
                Err(_) => continue,
            };
            let reserve = self.in_flight_reserve(key, &lookup);
            if reserve > self.prefetch_budget_bytes {
                continue;
            }
            self.yield_prefetch_room(reserve);
            let Some(worker) = self.prefetch.as_mut() else {
                break;
            };
            if worker.jobs.is_empty() {
                break;
            }
            let idx = worker.next_worker % worker.jobs.len();
            worker.next_worker = worker.next_worker.wrapping_add(1);
            let sent = worker.jobs[idx]
                .send(PrefetchJob {
                    key: key.clone(),
                    lookup,
                })
                .is_ok();
            if sent {
                worker.pending.insert(key.clone(), reserve);
                self.frame_load_attempts.insert(std::rc::Rc::from(key.as_slice()));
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
                    self.residency.note_size(&result.key, texture.width, texture.height);
                    self.residency.prefetch_decoded += 1;
                    self.residency.prefetch_decode_us =
                        self.residency.prefetch_decode_us.saturating_add(result.decode_us);
                    self.prefetch_in_flight_reserve = self
                        .prefetch_in_flight_reserve
                        .saturating_add(bytes.saturating_sub(self.prefetch_in_flight_reserve) / 8);
                    if bytes + self.prefetch_bytes + self.prefetch_in_flight_bytes() > self.prefetch_budget_bytes {
                        self.prefetch_dropped += 1;
                        continue;
                    }
                    self.prefetch_clock = self.prefetch_clock.wrapping_add(1);
                    let entry = Prefetched {
                        tex: yu_gfx::Pixels::new_as(texture, HoldKind::Cache),
                        used: self.prefetch_clock,
                        alpha_channel,
                    };
                    self.resident_assets
                        .publish(std::rc::Rc::from(result.key.as_slice()), &entry.tex);
                    self.resident_assets
                        .set_alpha_channel(std::rc::Rc::from(result.key.as_slice()), alpha_channel);
                    if let Some(old) = self.prefetch_pool.insert(result.key, entry) {
                        self.prefetch_bytes = self.prefetch_bytes.saturating_sub(old.tex.bytes());
                    }
                    self.prefetch_bytes = self.prefetch_bytes.saturating_add(bytes);
                    self.evict_prefetch();
                }

                PrefetchOutcome::Decoded(Err(_), _) => self.prefetch_errors += 1,
                PrefetchOutcome::ReadFailed => {}
            }
        }
    }

    fn yield_prefetch_room(&mut self, reserve: usize) {
        let mut candidates: Vec<(u64, Vec<u8>)> = self
            .prefetch_pool
            .iter()
            .map(|(key, entry)| (entry.used, key.clone()))
            .collect();
        candidates.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, key) in candidates {
            if self.prefetch_bytes + self.prefetch_in_flight_bytes() + reserve <= self.prefetch_budget_bytes {
                break;
            }
            if let Some(entry) = self.prefetch_pool.remove(&key) {
                self.prefetch_bytes = self.prefetch_bytes.saturating_sub(entry.tex.bytes());
                self.prefetch_yielded += 1;
            }
        }
    }

    pub(crate) fn evict_prefetch(&mut self) {
        if self.prefetch_bytes + self.prefetch_in_flight_bytes() <= self.prefetch_budget_bytes {
            return;
        }
        let mut candidates: Vec<(u64, Vec<u8>)> = self
            .prefetch_pool
            .iter()
            .map(|(key, entry)| (entry.used, key.clone()))
            .collect();
        candidates.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, key) in candidates {
            if self.prefetch_bytes + self.prefetch_in_flight_bytes() <= self.prefetch_budget_bytes {
                break;
            }
            if let Some(entry) = self.prefetch_pool.remove(&key) {
                self.prefetch_bytes = self.prefetch_bytes.saturating_sub(entry.tex.bytes());
                self.resident_assets.release_pixels(&key, &entry.tex);
                self.prefetch_dropped += 1;
            }
        }
    }

    pub fn try_promote_for_upload(&mut self, key: &[u8]) -> bool {
        if self.resident(key) {
            return true;
        }
        let Some(entry) = self.prefetch_pool.get(key) else {
            return false;
        };
        if self.budget_bytes != 0 && entry.tex.bytes() > self.budget_bytes.saturating_sub(self.resident_bytes) {
            return false;
        }
        self.promote_prefetch(key)
    }

    #[cfg(feature = "backend-wgpu")]
    pub(crate) fn prefetch_pending(&self, key: &[u8]) -> bool {
        self.prefetch
            .as_ref()
            .is_some_and(|worker| worker.pending.contains_key(key))
    }

    pub(crate) fn promote_prefetch(&mut self, key: &[u8]) -> bool {
        let Some(entry) = self.prefetch_pool.remove(key) else {
            return false;
        };
        self.prefetch_bytes = self.prefetch_bytes.saturating_sub(entry.tex.bytes());
        self.residency.prefetch_promote_bytes = self
            .residency
            .prefetch_promote_bytes
            .saturating_add(entry.tex.bytes() as u64);
        self.residency.note_repopulate(key);
        self.residency
            .note_size(key, entry.tex.get().width, entry.tex.get().height);
        self.decoded += 1;
        self.prefetch_hits += 1;
        self.set_alpha_channel(key, entry.alpha_channel);
        self.insert_cached(std::rc::Rc::from(key), Cached { result: Ok(entry.tex) });
        true
    }
}
