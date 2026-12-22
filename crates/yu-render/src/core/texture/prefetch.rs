use rustc_hash::FxHashSet;
use yu_vfs::DataSource;

use crate::core::texture::CacheKey;
use crate::core::texture::Cached;
use crate::core::texture::PREFETCH_MAX_PENDING;
use crate::core::texture::PREFETCH_WORKER_THREADS;
use crate::core::texture::PrefetchDone;
use crate::core::texture::PrefetchJob;
use crate::core::texture::PrefetchOutcome;
use crate::core::texture::PrefetchWorker;
use crate::core::texture::Prefetched;
use crate::core::texture::TextureStore;
use crate::core::texture::code;
use crate::core::texture::decode_asset;
use crate::core::texture::source_has_alpha_channel;
use crate::core::tuning::RenderTuning;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PrefetchStats {
    pub hits: u64,
    pub dropped: u64,
    pub errors: u64,
    pub bytes: usize,
    pub pending: usize,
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
                .spawn(move || {
                    while let Ok(job) = job_rx.recv() {
                        let outcome = match source.open(&job.lookup) {
                            Ok(bytes) => {
                                let result = std::panic::catch_unwind(|| decode_asset(&bytes, tuning))
                                    .unwrap_or_else(|_| Err("prefetch decode thread panicked".to_string()));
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
            jobs_tx.push(job_tx);
            handles.push(handle);
        }
        drop(done_tx);
        Ok(PrefetchWorker {
            jobs: jobs_tx,
            done: done_rx,
            handles,
            next_worker: 0,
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
    pub fn prefetch_stats(&self) -> PrefetchStats {
        PrefetchStats {
            hits: self.prefetch_hits,
            dropped: self.prefetch_dropped,
            errors: self.prefetch_errors,
            bytes: self.prefetch_bytes,
            pending: self.prefetch.as_ref().map_or(0, |w| w.pending.len()),
        }
    }

    #[cfg(feature = "backend-wgpu")]
    pub(crate) fn prefetch_slots(&self) -> usize {
        self.prefetch
            .as_ref()
            .map_or(0, |worker| PREFETCH_MAX_PENDING.saturating_sub(worker.pending.len()))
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
            if worker.jobs.is_empty() {
                break;
            }
            let idx = worker.next_worker % worker.jobs.len();
            worker.next_worker = worker.next_worker.wrapping_add(1);
            let sent = worker.jobs[idx]
                .send(PrefetchJob {
                    key: key.clone(),
                    resolved,
                    lookup,
                })
                .is_ok();
            if sent {
                worker.pending.insert(key.clone());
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
                        self.prefetch_bytes = self.prefetch_bytes.saturating_sub(old.tex.rgba.len());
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

    pub fn try_promote_for_upload(&mut self, key: &[u8]) -> bool {
        if self.resident(key) {
            return true;
        }
        let Some(entry) = self.prefetch_pool.get(key) else {
            return false;
        };
        if self.budget_bytes != 0 && entry.tex.rgba.len() > self.budget_bytes.saturating_sub(self.resident_bytes) {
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
}
