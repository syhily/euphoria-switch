use std::sync::Arc;
use std::sync::mpsc;

use rustc_hash::FxHashSet;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::ImageFormat;
use yu_vfs::DataSource;
use yu_vfs::LookupKey;

use crate::core::texture::Cached;
use crate::core::texture::Texture;
use crate::core::texture::TextureStore;
use crate::core::texture::code;
use crate::core::texture::decode_asset;
use crate::core::texture::display_bytes;
use crate::core::texture::has_extension;
use crate::core::texture::known_extension_format;
use crate::core::texture::source_has_alpha_channel;
use crate::core::tuning::RenderTuning;

type PreloadOutcome = Result<(usize, bool, Result<Texture, String>), Diag>;

struct PreloadJob {
    id: usize,
    lookup: LookupKey,
}

pub(crate) struct PreloadWorkerPool {
    jobs: Vec<mpsc::Sender<PreloadJob>>,
    done: mpsc::Receiver<(usize, PreloadOutcome)>,
    handles: Vec<std::thread::JoinHandle<()>>,
    next_worker: usize,
}

impl PreloadWorkerPool {
    fn spawn(source: Arc<dyn DataSource>, tuning: RenderTuning) -> std::io::Result<Self> {
        let workers = if cfg!(target_os = "horizon") {
            2
        } else {
            std::thread::available_parallelism().map_or(3, |n| n.get()).clamp(1, 8)
        };
        let (done_tx, done_rx) = mpsc::channel::<(usize, PreloadOutcome)>();
        let mut jobs_tx = Vec::with_capacity(workers);
        let mut handles = Vec::with_capacity(workers);
        for index in 0..workers {
            let (job_tx, job_rx) = mpsc::channel::<PreloadJob>();
            let source = Arc::clone(&source);
            let worker_done_tx = done_tx.clone();
            match std::thread::Builder::new()
                .name(format!("yu-asset-preload-{index}"))
                .spawn(move || {
                    while let Ok(job) = job_rx.recv() {
                        let outcome = load_one(&source, &job.lookup, tuning);
                        if worker_done_tx.send((job.id, outcome)).is_err() {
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
        })
    }

    fn run_batch(&mut self, jobs: &[(Vec<u8>, Vec<u8>, LookupKey)]) -> Vec<(usize, PreloadOutcome)> {
        let mut received: Vec<(usize, PreloadOutcome)> = Vec::with_capacity(jobs.len());
        let mut seen = vec![false; jobs.len()];
        let mut sent = 0usize;
        for (index, (_, _, lookup)) in jobs.iter().enumerate() {
            let len = self.jobs.len();
            if len == 0 {
                break;
            }
            let start = self.next_worker;
            self.next_worker = self.next_worker.wrapping_add(1);
            let mut delivered = false;
            for attempt in 0..len {
                let slot = (start + attempt) % len;
                if self.jobs[slot]
                    .send(PreloadJob {
                        id: index,
                        lookup: lookup.clone(),
                    })
                    .is_ok()
                {
                    delivered = true;
                    break;
                }
            }
            if delivered {
                sent += 1;
            }
        }

        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
        while received.len() < sent {
            let now = std::time::Instant::now();
            if now >= deadline {
                break;
            }
            match self.done.recv_timeout(deadline - now) {
                Ok((id, outcome)) => {
                    if id < jobs.len() && !seen[id] {
                        seen[id] = true;
                        received.push((id, outcome));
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
                Ok(lookup) => {
                    let candidate = lookup.as_bytes().to_vec();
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
        let tuning = self.tuning;
        let source = Arc::clone(&self.source);

        let mut decoded: Vec<(usize, PreloadOutcome)> = if jobs.len() == 1 {
            vec![(0, load_one(source.as_ref(), &jobs[0].2, tuning))]
        } else {
            if self.preload_pool.is_none()
                && let Ok(pool) = PreloadWorkerPool::spawn(Arc::clone(&source), tuning)
            {
                self.preload_pool = Some(pool);
            }
            match self.preload_pool.as_mut() {
                Some(pool) => {
                    let mut done = pool.run_batch(&jobs);
                    let mut have = vec![false; jobs.len()];
                    for (id, _) in &done {
                        if *id < have.len() {
                            have[*id] = true;
                        }
                    }
                    for (index, (_, _, lookup)) in jobs.iter().enumerate() {
                        if !have[index] {
                            done.push((index, load_one(source.as_ref(), lookup, tuning)));
                        }
                    }
                    done
                }
                None => jobs
                    .iter()
                    .enumerate()
                    .map(|(index, (_, _, lookup))| (index, load_one(source.as_ref(), lookup, tuning)))
                    .collect(),
            }
        };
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
                self.set_alpha_channel(key, has_alpha);
                Cached {
                    result: Ok(std::rc::Rc::new(texture)),
                }
            }
            Err(err) => Cached {
                result: Err(Diag::recoverable(code::DECODE, Boundary::Data)
                    .at_data(candidate.clone(), 0)
                    .with_detail(format!("hit {} but decoding failed: {err}", display_bytes(candidate)))),
            },
        };
        self.insert_cached(std::rc::Rc::from(key.as_slice()), cached);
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
