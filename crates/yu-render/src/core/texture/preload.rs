use std::sync::Arc;
use std::sync::mpsc;
use std::time::Duration;
use std::time::Instant;

use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::HoldKind;
use yu_gfx::ImageFormat;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;

use crate::core::texture::Cached;
use crate::core::texture::DECODE;
use crate::core::texture::MISSING;
use crate::core::texture::Texture;
use crate::core::texture::TextureStore;
use crate::core::texture::decode_asset;
use crate::core::texture::display_bytes;
use crate::core::texture::has_extension;
use crate::core::texture::known_extension_format;
use crate::core::texture::source_has_alpha_channel;
use crate::core::tuning::RenderTuning;

type PreloadOutcome = Result<(usize, bool, Result<Texture, String>), Diag>;

struct PreloadJob {
    job_id: u64,
    lookup: LookupKey,
}

pub(crate) struct PreloadWorkerPool {
    jobs: Vec<mpsc::Sender<PreloadJob>>,
    done: mpsc::Receiver<(u64, PreloadOutcome)>,
    handles: Vec<std::thread::JoinHandle<()>>,
    next_worker: usize,
    next_job_id: u64,
}

impl PreloadWorkerPool {
    pub(crate) fn spawn(source: Arc<dyn DataSource>, tuning: RenderTuning) -> std::io::Result<Self> {
        let workers = if cfg!(target_os = "horizon") {
            2
        } else {
            std::thread::available_parallelism().map_or(3, |n| n.get()).clamp(1, 8)
        };
        let (done_tx, done_rx) = mpsc::channel::<(u64, PreloadOutcome)>();
        let mut jobs_tx = Vec::with_capacity(workers);
        let mut handles = Vec::with_capacity(workers);
        for index in 0..workers {
            let (job_tx, job_rx) = mpsc::channel::<PreloadJob>();
            let source = Arc::clone(&source);
            let worker_done_tx = done_tx.clone();
            match std::thread::Builder::new()
                .name(format!("yu-asset-preload-{index}"))
                .stack_size(1024 * 1024)
                .spawn(move || {
                    while let Ok(job) = job_rx.recv() {
                        let job_id = job.job_id;
                        let outcome = load_one(&source, &job.lookup, tuning);
                        if worker_done_tx.send((job_id, outcome)).is_err() {
                            break;
                        }
                    }
                }) {
                Ok(handle) => {
                    jobs_tx.push(job_tx);
                    handles.push(handle);
                }
                Err(error) => {
                    drop(job_tx);
                    for tx in jobs_tx.drain(..) {
                        drop(tx);
                    }
                    for handle in handles.drain(..) {
                        let _ = handle.join();
                    }
                    drop(done_tx);
                    return Err(error);
                }
            }
        }
        drop(done_tx);
        Ok(Self {
            jobs: jobs_tx,
            done: done_rx,
            handles,
            next_worker: 0,
            next_job_id: 1,
        })
    }

    fn allocate_id(&mut self) -> u64 {
        let id = self.next_job_id;
        self.next_job_id = self.next_job_id.wrapping_add(1);
        id
    }

    fn wait_ids(&self, ids: &[u64], timeout: Duration) -> Vec<(u64, PreloadOutcome)> {
        let mut received: Vec<(u64, PreloadOutcome)> = Vec::with_capacity(ids.len());
        if ids.is_empty() {
            return received;
        }
        let wanted: FxHashSet<u64> = ids.iter().copied().collect();
        let mut seen: FxHashSet<u64> = FxHashSet::default();
        let deadline = Instant::now() + timeout;
        while seen.len() < wanted.len() {
            let now = Instant::now();
            if now >= deadline {
                break;
            }
            match self.done.recv_timeout(deadline - now) {
                Ok((job_id, outcome)) => {
                    if wanted.contains(&job_id) && seen.insert(job_id) {
                        received.push((job_id, outcome));
                    }
                }
                Err(mpsc::RecvTimeoutError::Timeout | mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        received
    }
}

impl Drop for PreloadWorkerPool {
    fn drop(&mut self) {
        self.jobs.clear();
        for handle in self.handles.drain(..) {
            let _ = handle.join();
        }
    }
}

fn load_one(source: &dyn DataSource, lookup: &LookupKey, tuning: RenderTuning) -> PreloadOutcome {
    match source.open(lookup) {
        Ok(bytes) => {
            let len = bytes.len();
            let has_alpha = source_has_alpha_channel(&bytes);
            let result = std::panic::catch_unwind(|| decode_asset(&bytes, tuning))
                .unwrap_or_else(|_| Err("PNG decode thread panicked".to_string()));
            Ok((len, has_alpha, result))
        }
        Err(diag) => Err(diag),
    }
}

impl TextureStore {
    pub(crate) fn harvest_preloads(&mut self) {
        let mut finished: Vec<(u64, PreloadOutcome)> = Vec::new();
        if let Some(pool) = self.preload_pool.as_ref() {
            while let Ok((job_id, outcome)) = pool.done.try_recv() {
                finished.push((job_id, outcome));
            }
        }
        for (job_id, outcome) in finished {
            if let Some((key, candidate, _)) = self.pending_preloads.remove(&job_id) {
                self.apply_preload_outcome(&key, &candidate, outcome);
            }
        }
    }

    fn apply_preload_outcome(&mut self, key: &[u8], candidate: &[u8], outcome: PreloadOutcome) {
        match outcome {
            Ok((_bytes, has_alpha, result)) => {
                self.store_preload_result(key, result, has_alpha, candidate);
            }
            Err(diag) => {
                self.insert_cached(
                    std::rc::Rc::from(key),
                    Cached {
                        result: Err(Diag::recoverable(MISSING, Boundary::Data)
                            .at_data(candidate.to_vec(), 0)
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

    pub fn preload_parallel(&mut self, keys: &[Vec<u8>]) {
        self.drain_prefetch();
        self.harvest_preloads();
        for key in keys {
            if !self.cache.contains_key(key.as_slice()) {
                self.promote_prefetch(key);
            }
        }
        let jobs: Vec<(Vec<u8>, Vec<u8>, LookupKey)> = {
            let inflight: FxHashSet<Vec<u8>> = self.pending_preloads.values().map(|(key, _, _)| key.clone()).collect();
            let mut seen: FxHashSet<Vec<u8>> = FxHashSet::default();
            let mut out = Vec::new();
            for key in keys {
                if self.cache.contains_key(key.as_slice())
                    || inflight.contains(key.as_slice())
                    || !seen.insert(key.clone())
                {
                    continue;
                }
                match self.resolve_lookup(key) {
                    Ok(lookup) => {
                        let candidate = lookup.as_bytes().to_vec();
                        out.push((key.clone(), candidate, lookup));
                    }
                    Err(cached) => {
                        self.insert_cached(std::rc::Rc::from(key.as_slice()), cached);
                    }
                }
            }
            out
        };
        if jobs.is_empty() {
            return;
        }
        let tuning = self.tuning;
        let source = Arc::clone(&self.source);
        if jobs.len() == 1 {
            let (key, candidate, lookup) = &jobs[0];
            let outcome = load_one(source.as_ref(), lookup, tuning);
            self.apply_preload_outcome(key, candidate, outcome);
            return;
        }

        if self.preload_pool.is_none()
            && let Ok(pool) = PreloadWorkerPool::spawn(Arc::clone(&source), tuning)
        {
            self.preload_pool = Some(pool);
        }
        if self.preload_pool.is_none() {
            for (key, candidate, lookup) in &jobs {
                let outcome = load_one(source.as_ref(), lookup, tuning);
                self.apply_preload_outcome(key, candidate, outcome);
            }
            return;
        }

        let mut batch_ids: Vec<u64> = Vec::with_capacity(jobs.len());
        let mut inline_done: FxHashMap<u64, (Vec<u8>, Vec<u8>, PreloadOutcome)> = FxHashMap::default();
        let mut to_track: Vec<(u64, Vec<u8>, Vec<u8>, LookupKey)> = Vec::new();
        if let Some(pool) = self.preload_pool.as_mut() {
            for (key, candidate, lookup) in jobs {
                let job_id = pool.allocate_id();
                let mut delivered_ok = false;
                if !pool.jobs.is_empty() {
                    let start = pool.next_worker;
                    for slot in 0..pool.jobs.len() {
                        let idx = (start + slot) % pool.jobs.len();
                        if pool.jobs[idx]
                            .send(PreloadJob {
                                job_id,
                                lookup: lookup.clone(),
                            })
                            .is_ok()
                        {
                            pool.next_worker = idx.wrapping_add(1);
                            delivered_ok = true;
                            break;
                        }
                    }
                }
                batch_ids.push(job_id);
                if delivered_ok {
                    to_track.push((job_id, key, candidate, lookup));
                } else {
                    let outcome = load_one(source.as_ref(), &lookup, tuning);
                    inline_done.insert(job_id, (key, candidate, outcome));
                }
            }
        }
        for (job_id, key, candidate, lookup) in to_track {
            self.pending_preloads.insert(job_id, (key, candidate, lookup));
        }

        let budget = if cfg!(target_os = "horizon") {
            Duration::from_millis(4)
        } else {
            Duration::from_secs(30)
        };
        let completed = self
            .preload_pool
            .as_ref()
            .map_or_else(Vec::new, |pool| pool.wait_ids(&batch_ids, budget));
        let mut completed_map: FxHashMap<u64, PreloadOutcome> = completed.into_iter().collect();
        for job_id in &batch_ids {
            if let Some(outcome) = completed_map.remove(job_id) {
                if let Some((key, candidate, _)) = self.pending_preloads.remove(job_id) {
                    self.apply_preload_outcome(&key, &candidate, outcome);
                }
            } else if let Some((key, candidate, outcome)) = inline_done.remove(job_id) {
                self.apply_preload_outcome(&key, &candidate, outcome);
            }
        }

        if !cfg!(target_os = "horizon") {
            let leftover: Vec<u64> = batch_ids
                .into_iter()
                .filter(|id| self.pending_preloads.contains_key(id))
                .collect();
            for job_id in leftover {
                if let Some((key, candidate, lookup)) = self.pending_preloads.remove(&job_id) {
                    let outcome = load_one(source.as_ref(), &lookup, tuning);
                    self.apply_preload_outcome(&key, &candidate, outcome);
                }
            }
        }
    }

    fn store_preload_result(&mut self, key: &[u8], result: Result<Texture, String>, has_alpha: bool, candidate: &[u8]) {
        let cached = match result {
            Ok(texture) => {
                self.decoded += 1;
                self.set_alpha_channel(key, has_alpha);
                Cached {
                    result: Ok(yu_gfx::Pixels::new_as(texture, HoldKind::Cache)),
                }
            }
            Err(err) => Cached {
                result: Err(Diag::recoverable(DECODE, Boundary::Data)
                    .at_data(candidate.to_vec(), 0)
                    .with_detail(format!("hit {} but decoding failed: {err}", display_bytes(candidate)))),
            },
        };
        self.insert_cached(std::rc::Rc::from(key), cached);
    }

    pub(crate) fn candidates(&self, key: &[u8]) -> Vec<(Vec<u8>, Option<ImageFormat>)> {
        let mut out = Vec::new();
        if has_extension(key) {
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

        if !has_extension(key) && !self.probe_order.iter().any(|f| f.extension() == Some(".webp")) {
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
