use rustc_hash::FxHashSet;

use crate::core::texture::CacheKey;
use crate::core::texture::Cached;
use crate::core::texture::Entry;
use crate::core::texture::MAX_FAILED_CACHE_ENTRIES;
use crate::core::texture::TextureStore;

impl TextureStore {
    #[must_use]
    pub fn resident_bytes(&self) -> usize {
        self.resident_bytes
    }

    #[must_use]
    pub fn budget_bytes(&self) -> usize {
        self.budget_bytes
    }

    pub fn prefetch_bytes(&self) -> usize {
        self.prefetch_bytes + self.prefetch_in_flight_bytes()
    }

    #[must_use]
    pub fn prefetch_budget_bytes(&self) -> usize {
        self.prefetch_budget_bytes
    }

    pub(super) fn prefetch_in_flight_bytes(&self) -> usize {
        self.prefetch.as_ref().map_or(0, |worker| worker.pending.values().sum())
    }

    pub fn set_budget_bytes(&mut self, bytes: usize) {
        self.budget_bytes = bytes;
    }

    pub fn take_evicted_keys(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.evicted_keys)
    }

    pub fn resident_assets(&self) -> yu_gfx::ResidentAssets {
        self.resident_assets.clone()
    }

    pub fn set_resident_assets(&mut self, assets: yu_gfx::ResidentAssets) {
        for (key, entry) in self.cache.iter() {
            if let Ok(pixels) = &entry.cached.result {
                assets.publish(std::rc::Rc::clone(key), pixels);
                assets.set_alpha_channel(std::rc::Rc::clone(key), entry.alpha_channel);
            }
        }
        self.resident_assets = assets;
    }

    pub(super) fn insert_cached(&mut self, key: CacheKey, cached: Cached) {
        match &cached.result {
            Ok(pixels) => self.resident_assets.publish(key.clone(), pixels),
            Err(_) => {
                self.resident_assets.mark_missing(&key);
                self.resident_assets.forget(&key);
            }
        }
        self.clock = self.clock.wrapping_add(1);
        let bytes = cached.result.as_ref().map_or(0, |texture| texture.bytes());
        let entry = Entry {
            cached,
            bytes,
            used: self.clock,
            inserted: self.clock,
            touched_frame: self.residency.frame,
            alpha_channel: self.resident_assets.has_alpha_channel(&key),
            issue: None,
        };
        if let Some(old) = self.cache.insert(key.clone(), entry) {
            self.resident_bytes = self.resident_bytes.saturating_sub(old.bytes);
            if old.bytes == 0 {
                self.failed_entries = self.failed_entries.saturating_sub(1);
            }
        }
        self.resident_bytes = self.resident_bytes.saturating_add(bytes);
        if bytes == 0 {
            self.failed_entries = self.failed_entries.saturating_add(1);
        }
        self.fresh.insert(key);
    }

    pub(super) fn enforce_failed_cap(&mut self) {
        if self.failed_entries <= MAX_FAILED_CACHE_ENTRIES {
            return;
        }
        let mut failed: Vec<(CacheKey, u64)> = self
            .cache
            .iter()
            .filter(|(_, entry)| entry.bytes == 0)
            .map(|(key, entry)| (key.clone(), entry.used))
            .collect();
        if failed.len() <= MAX_FAILED_CACHE_ENTRIES {
            return;
        }
        failed.sort_by(|(ka, ua), (kb, ub)| ua.cmp(ub).then_with(|| ka.cmp(kb)));
        let excess = failed.len() - MAX_FAILED_CACHE_ENTRIES;
        for (key, _) in failed.into_iter().take(excess) {
            if self.cache.remove(&key).is_some() {
                self.failed_entries = self.failed_entries.saturating_sub(1);
            }
            self.fresh.remove(&key);
        }
    }

    pub(super) fn enforce_budget(&mut self, skip_fresh: bool, live: &FxHashSet<&[u8]>) {
        self.enforce_failed_cap();
        if self.budget_bytes == 0 {
            return;
        }
        if self.resident_bytes <= self.budget_bytes {
            self.budget_warned = false;
            return;
        }
        let mut candidates: Vec<(u64, CacheKey)> = self
            .cache
            .iter()
            .filter(|(key, entry)| {
                entry.bytes > 0
                    && !(skip_fresh && self.fresh.contains(&key[..]))
                    && !self.residency.frame_touches.contains(&key[..])
                    && entry.touched_frame.saturating_add(self.residency.warm_frames) < self.residency.frame
                    && !live.contains(&key[..])
                    && entry.cached.result.as_ref().is_ok_and(|texture| texture.is_evictable())
            })
            .map(|(key, entry)| (entry.used, key.clone()))
            .collect();
        candidates.sort_unstable_by(|a, b| a.0.cmp(&b.0).then_with(|| a.1.cmp(&b.1)));
        for (_, key) in candidates {
            if self.resident_bytes <= self.budget_bytes {
                break;
            }
            self.fresh.remove(&key);
            if let Some(entry) = self.cache.remove(&key) {
                self.residency.evictions += 1;
                self.residency.note_eviction(&key);
                if let Ok(pixels) = &entry.cached.result {
                    self.resident_assets.release_pixels(&key, pixels);
                }
                self.resident_bytes = self.resident_bytes.saturating_sub(entry.bytes);
                if entry.bytes == 0 {
                    self.failed_entries = self.failed_entries.saturating_sub(1);
                }
                self.evicted_keys.push(key.to_vec());
            }
        }
        if self.resident_bytes <= self.budget_bytes {
            self.budget_warned = false;
        } else if !self.budget_warned {
            self.budget_warned = true;
            log::warn!(
                target: "yu-render",
                "[asset] cache over budget ({}B > {}B); live surfaces still reference the remainder",
                self.resident_bytes,
                self.budget_bytes
            );
        }
    }
}
