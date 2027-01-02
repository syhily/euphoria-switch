use yu_gfx::HoldKind;
use yu_gfx::LayerId;
use yu_gfx::Pixels;

use crate::core::text::TextComposer;

#[cfg(target_os = "horizon")]
const BASE_CACHE_BUDGET_BYTES: u64 = 12 * 1024 * 1024;
#[cfg(not(target_os = "horizon"))]
const BASE_CACHE_BUDGET_BYTES: u64 = 64 * 1024 * 1024;
#[cfg(target_os = "horizon")]
const BASE_CACHE_MAX_ENTRIES: usize = 24;
#[cfg(not(target_os = "horizon"))]
const BASE_CACHE_MAX_ENTRIES: usize = 32;

pub(super) struct BaseCacheEntry {
    pub(super) texture: Pixels,
    pub(super) last_use: u64,
    pub(super) bytes: u64,
}

impl TextComposer {
    pub fn cached_base(&mut self, layer: &LayerId, base_hash: u64) -> Option<Pixels> {
        if !self.base_cache_enabled {
            return None;
        }
        let key = (layer.clone(), base_hash);
        let entry = self.base_cache.get_mut(&key)?;
        self.cache_clock += 1;
        entry.last_use = self.cache_clock;
        Some(entry.texture.share_as(HoldKind::Cache))
    }

    pub fn store_base(&mut self, layer: &LayerId, base_hash: u64, texture: &Pixels) {
        if !self.base_cache_enabled {
            return;
        }
        let texture = texture.share_as(HoldKind::Cache);
        let bytes = texture.bytes() as u64;
        let key = (layer.clone(), base_hash);
        if let Some(old) = self.base_cache.remove(&key) {
            self.base_cache_bytes = self.base_cache_bytes.saturating_sub(old.bytes);
        }
        if bytes > BASE_CACHE_BUDGET_BYTES {
            return;
        }
        if self.base_cache_bytes + bytes > BASE_CACHE_BUDGET_BYTES || self.base_cache.len() >= BASE_CACHE_MAX_ENTRIES {
            let mut ranked: Vec<(u64, (LayerId, u64))> =
                self.base_cache.iter().map(|(k, e)| (e.last_use, k.clone())).collect();
            ranked.sort_unstable_by_key(|(last_use, _)| *last_use);
            let mut cursor = 0usize;
            while cursor < ranked.len()
                && (self.base_cache_bytes + bytes > BASE_CACHE_BUDGET_BYTES
                    || self.base_cache.len() >= BASE_CACHE_MAX_ENTRIES)
            {
                let victim = &ranked[cursor].1;
                if let Some(old) = self.base_cache.remove(victim) {
                    self.base_cache_bytes = self.base_cache_bytes.saturating_sub(old.bytes);
                }
                cursor += 1;
            }
        }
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
