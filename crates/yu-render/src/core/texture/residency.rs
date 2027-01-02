use std::time::Duration;
use std::time::Instant;

use rustc_hash::FxHashMap;
use rustc_hash::FxHashSet;

use crate::core::texture::CacheKey;

const REMEMBERED_EVICTIONS: usize = 4096;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct AssetResidency {
    pub bytes: usize,

    pub exclusive_bytes: usize,

    pub pinned_bytes: usize,

    pub entries: usize,

    pub resolve_hits: u64,

    pub adoptions: u64,

    pub sync_loads: u64,

    pub sync_decode_us: u64,

    pub evictions: u64,

    pub remigrations: u64,

    pub remig_gaps: yu_gfx::surface::composite::ReloadGaps,

    pub frame_touches: usize,

    pub frame_touch_bytes: usize,

    pub warm_frames: u64,

    pub prefetch_promote_bytes: u64,

    pub prefetch_decode_us: u64,

    pub prefetch_decoded: u64,
}

#[derive(Default)]
pub(crate) struct Residency {
    pub resolve_hits: u64,

    pub adoptions: u64,

    pub sync_loads: u64,

    pub sync_decode_us: u64,

    pub evictions: u64,

    pub remigrations: u64,

    pub remig_gaps: yu_gfx::surface::composite::ReloadGaps,

    pub recently_evicted: FxHashMap<CacheKey, Instant>,

    pub frame_touches: FxHashSet<CacheKey>,

    pub frame_touch_bytes: usize,

    pub frame: u64,

    pub warm_frames: u64,

    pub prefetch_promote_bytes: u64,

    pub prefetch_decode_us: u64,

    pub prefetch_decoded: u64,

    pub decoded_sizes: FxHashMap<CacheKey, (u32, u32)>,
}

impl Residency {
    pub(crate) fn note_repopulate(&mut self, key: &[u8]) {
        if let Some(evicted_at) = self.recently_evicted.remove(key) {
            self.remigrations += 1;
            let bucket = yu_gfx::surface::composite::reload_gap_bucket(evicted_at.elapsed());
            self.remig_gaps[bucket] += 1;
        }
    }

    pub(crate) fn note_decode(&mut self, key: &[u8], width: u32, height: u32, elapsed: Duration) {
        self.note_repopulate(key);
        self.note_size(key, width, height);
        self.sync_loads += 1;
        self.sync_decode_us = self.sync_decode_us.saturating_add(elapsed.as_micros() as u64);
    }

    pub(crate) fn note_eviction(&mut self, key: &CacheKey) {
        if self.recently_evicted.len() >= REMEMBERED_EVICTIONS {
            self.recently_evicted.clear();
        }
        self.recently_evicted.insert(std::rc::Rc::clone(key), Instant::now());
    }

    pub(crate) fn note_size(&mut self, key: &[u8], width: u32, height: u32) {
        self.decoded_sizes.insert(std::rc::Rc::from(key), (width, height));
    }

    pub(crate) fn known_size(&self, key: &[u8]) -> Option<usize> {
        self.decoded_sizes
            .get(key)
            .map(|(width, height)| *width as usize * *height as usize * 4)
    }

    pub(crate) fn snapshot(
        &self,
        bytes: usize,
        exclusive_bytes: usize,
        pinned_bytes: usize,
        entries: usize,
    ) -> AssetResidency {
        AssetResidency {
            bytes,
            exclusive_bytes,
            pinned_bytes,
            entries,
            resolve_hits: self.resolve_hits,
            adoptions: self.adoptions,
            sync_loads: self.sync_loads,
            sync_decode_us: self.sync_decode_us,
            evictions: self.evictions,
            remigrations: self.remigrations,
            remig_gaps: self.remig_gaps,
            frame_touches: self.frame_touches.len(),
            frame_touch_bytes: self.frame_touch_bytes,
            warm_frames: self.warm_frames,
            prefetch_promote_bytes: self.prefetch_promote_bytes,
            prefetch_decode_us: self.prefetch_decode_us,
            prefetch_decoded: self.prefetch_decoded,
        }
    }
}
