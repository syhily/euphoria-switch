use super::*;

impl TextureStore {
    pub fn set_budget_bytes(&mut self, bytes: usize) {
        self.budget_bytes = bytes;
        let live = FxHashSet::default();
        self.enforce_budget(false, &live);
    }

    #[must_use]
    pub fn resident_bytes(&self) -> usize {
        self.resident_bytes
    }

    #[must_use]
    pub fn evicted_count(&self) -> u64 {
        self.evicted
    }

    pub fn take_evicted_keys(&mut self) -> Vec<Vec<u8>> {
        std::mem::take(&mut self.evicted_keys)
    }

    pub fn resident_assets(&self) -> yu_gfx::ResidentAssets {
        self.resident_assets.clone()
    }

    #[cfg(feature = "backend-wgpu")]
    pub(crate) fn is_current(&self, asset: &yu_gfx::FrozenAsset) -> bool {
        self.cache
            .get(&asset.key)
            .and_then(|entry| entry.cached.result.as_ref().ok())
            .is_some_and(|pixels| std::rc::Rc::ptr_eq(pixels, asset.pixels()))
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
        let bytes = cached
            .result
            .as_ref()
            .map(|texture| texture.rgba.len())
            .unwrap_or(0);
        let entry = Entry {
            cached,
            bytes,
            used: self.clock,
            inserted: self.clock,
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

    pub(super) fn budget_victim(
        &self,
        skip_fresh: bool,
        live: &FxHashSet<&[u8]>,
    ) -> Option<CacheKey> {
        self.cache
            .iter()
            .filter(|(_, entry)| entry.bytes > 0)
            .filter(|(key, _)| !(skip_fresh && self.fresh.contains(&key[..])))
            .filter(|(key, _)| !live.contains(&key[..]))
            .filter(|(_, entry)| {
                entry
                    .cached
                    .result
                    .as_ref()
                    .ok()
                    .is_some_and(|texture| std::rc::Rc::strong_count(texture) == 1)
            })
            .min_by(|(ka, a), (kb, b)| a.used.cmp(&b.used).then_with(|| ka.cmp(kb)))
            .map(|(key, _)| key.clone())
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
        while self.resident_bytes > self.budget_bytes {
            let Some(key) = self.budget_victim(skip_fresh, live) else {
                if !self.budget_warned {
                    self.budget_warned = true;
                    log::warn!(
                        target: "yu-render",
                        "[asset] cache over budget ({}B > {}B); live surfaces still reference the remainder",
                        self.resident_bytes,
                        self.budget_bytes
                    );
                }
                break;
            };
            self.fresh.remove(&key);
            if let Some(entry) = self.cache.remove(&key) {
                self.resident_assets.forget(&key);
                self.resident_bytes = self.resident_bytes.saturating_sub(entry.bytes);
                if entry.bytes == 0 {
                    self.failed_entries = self.failed_entries.saturating_sub(1);
                }
                self.evicted += 1;
                if self.tuning.asset_timing {
                    log::debug!(
                        target: "yu-render",
                        "[asset] evicted cached asset {} ({}B)",
                        display_bytes(&key),
                        entry.bytes
                    );
                }

                self.evicted_keys.push(key.to_vec());
            }
        }
    }
}
