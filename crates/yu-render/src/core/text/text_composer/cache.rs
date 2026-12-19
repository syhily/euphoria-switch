use super::*;

impl TextComposer {
    pub(super) fn evict_compose_cache(&mut self) {
        while self.compose_cache.len() > COMPOSE_CACHE_MAX_ENTRIES || self.cache_bytes > COMPOSE_CACHE_BUDGET_BYTES {
            let mut victims: Vec<(u64, LayerId)> = self
                .compose_cache
                .iter()
                .map(|(id, entry)| (entry.last_use, id.clone()))
                .collect();
            if victims.is_empty() {
                break;
            }
            victims.sort_unstable_by_key(|(last_use, _)| *last_use);
            let drop_n = (victims.len() / 8).max(1);
            for (_, id) in victims.into_iter().take(drop_n) {
                if let Some(entry) = self.compose_cache.remove(&id) {
                    self.cache_bytes = self.cache_bytes.saturating_sub(entry.bytes);
                }
            }
        }
    }
    pub fn begin_frame_stats(&mut self) {
        self.frame_stats = ComposeFrameStats::default();
    }
    #[must_use]
    pub fn take_frame_stats(&mut self) -> ComposeFrameStats {
        std::mem::replace(&mut self.frame_stats, ComposeFrameStats::default())
    }
    pub fn forget_compose_cache(&mut self, layer: &LayerId) {
        if let Some(entry) = self.compose_cache.remove(layer) {
            self.cache_bytes = self.cache_bytes.saturating_sub(entry.bytes);
        }
        self.base_cache.retain(|(id, _), _| id != layer);
        self.base_cache_bytes = self.base_cache.values().map(|e| e.bytes).sum();
    }
    pub fn set_base_cache_enabled(&mut self, on: bool) {
        self.base_cache_enabled = on;
    }
    pub fn cached_base(&mut self, layer: &LayerId, base_hash: u64) -> Option<Rc<Texture>> {
        if !self.base_cache_enabled {
            return None;
        }
        let key = (layer.clone(), base_hash);
        let entry = self.base_cache.get_mut(&key)?;
        self.cache_clock += 1;
        entry.last_use = self.cache_clock;
        self.frame_stats.base_cache_hits += 1;
        Some(Rc::clone(&entry.texture))
    }
    pub fn store_base(&mut self, layer: &LayerId, base_hash: u64, texture: Rc<Texture>) {
        if !self.base_cache_enabled {
            return;
        }
        let bytes = texture.rgba.len() as u64;
        let key = (layer.clone(), base_hash);
        if let Some(old) = self.base_cache.remove(&key) {
            self.base_cache_bytes = self.base_cache_bytes.saturating_sub(old.bytes);
        }
        if bytes > BASE_CACHE_BUDGET_BYTES {
            return;
        }
        while self.base_cache_bytes + bytes > BASE_CACHE_BUDGET_BYTES || self.base_cache.len() >= BASE_CACHE_MAX_ENTRIES
        {
            let victim = self
                .base_cache
                .iter()
                .min_by_key(|(_, entry)| entry.last_use)
                .map(|(key, _)| key.clone());
            let Some(victim) = victim else {
                break;
            };
            if let Some(old) = self.base_cache.remove(&victim) {
                self.base_cache_bytes = self.base_cache_bytes.saturating_sub(old.bytes);
            }
        }
        self.frame_stats.base_cache_stores += 1;
        self.cache_clock += 1;
        self.base_cache.insert(
            key,
            BaseCacheEntry {
                texture,
                last_use: self.cache_clock,
                bytes,
            },
        );
        self.base_cache_bytes += bytes;
    }

    pub fn clear_text_caches(&mut self) {
        self.compose_cache.clear();
        self.base_cache.clear();
        self.cache_bytes = 0;
        self.base_cache_bytes = 0;
    }

    pub(crate) fn invalidate_font_caches(&mut self, catalog: bool) {
        self.faces.clear();
        self.ascent_cache.clear();
        self.compose_cache.clear();
        self.base_cache.clear();
        self.cache_bytes = 0;
        self.base_cache_bytes = 0;
        if catalog {
            self.catalog_cache = None;
            self.catalog_faces = None;
        }
        if let Some(renderer) = self.renderer.as_mut() {
            renderer.clear_cache();
        }
    }
}
