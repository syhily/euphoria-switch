use rustc_hash::FxHashSet;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::ImageFormat;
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
                    Ok((has_alpha, result))
                }
                Err(diag) => Err(diag),
            };
            let elapsed_us = u64::try_from(started.elapsed().as_micros()).unwrap_or(u64::MAX);
            self.decode_us = self.decode_us.saturating_add(elapsed_us);
            match outcome {
                Ok((has_alpha, result)) => {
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
                                    let result = std::panic::catch_unwind(|| decode_asset(&bytes, tuning))
                                        .unwrap_or_else(|_| Err("PNG decode thread panicked".to_string()));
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
                    .with_detail(format!("hit {} but decoding failed: {err}", display_bytes(candidate)))),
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

        if !has_extension(key, self.codec) && !self.probe_order.iter().any(|f| f.extension() == Some(".webp")) {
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
