use std::rc::Rc;

use yu_gfx::LayerId;

use crate::core::text::TextComposer;
use crate::core::texture::Texture;

const BASE_CACHE_BUDGET_BYTES: u64 = 64 * 1024 * 1024;
const BASE_CACHE_MAX_ENTRIES: usize = 32;

pub(super) struct BaseCacheEntry {
    pub(super) texture: Rc<Texture>,
    pub(super) last_use: u64,
    pub(super) bytes: u64,
}

impl TextComposer {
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
}
