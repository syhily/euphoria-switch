use std::rc::Rc;

use crate::wgpu::TextureStore;
use crate::wgpu::WgpuRenderer;
use crate::wgpu::WgpuSnapshotSource;
use crate::wgpu::readback;

impl WgpuRenderer {
    pub fn preload_assets(&mut self, keys: &[Vec<u8>]) -> (u64, u64) {
        self.textures.preload_parallel(keys);
        let mut errors = 0u64;
        for key in keys {
            if let Err(diag) = self.textures.resolve(key) {
                errors += 1;

                log::debug!(
                    target: "yu-render",
                    "[asset] preload miss key={}: {} {}",
                    String::from_utf8_lossy(key),
                    diag.code,
                    diag.detail
                );
            }
        }
        (keys.len() as u64, errors)
    }

    pub fn prefetch_assets(&mut self, keys: &[Vec<u8>]) -> u64 {
        self.textures.prefetch_request(keys)
    }

    pub fn queue_warm_uploads(&mut self, keys: Vec<Vec<u8>>) {
        self.warm_uploads.clear();
        if self.tuning.warm_upload_budget_us == 0 {
            self.warm_requests = Default::default();
            return;
        }
        self.warm_requests = keys.into_iter();
        self.refill_warm_requests();
    }

    pub fn extend_warm_uploads(&mut self, keys: &[Vec<u8>]) {
        if self.tuning.warm_upload_budget_us == 0 || !self.prefetch_enabled() {
            return;
        }
        let mut known: rustc_hash::FxHashSet<&[u8]> = rustc_hash::FxHashSet::default();
        for existing in self.warm_uploads.iter().chain(self.warm_requests.as_slice().iter()) {
            known.insert(existing.as_slice());
        }
        let mut fresh: Vec<Vec<u8>> = Vec::new();
        for key in keys {
            if self.gpu.gpu_textures.asset_id(key).is_some() || known.contains(key.as_slice()) {
                continue;
            }
            known.insert(key.as_slice());
            fresh.push(key.clone());
        }
        if fresh.is_empty() {
            return;
        }
        let mut queue: Vec<Vec<u8>> = self.warm_requests.by_ref().collect();
        queue.extend(fresh);
        self.warm_requests = queue.into_iter();
    }

    pub(super) fn refill_warm_requests(&mut self) {
        if !self.prefetch_enabled() {
            self.warm_requests = Default::default();
            return;
        }
        let count = self.warm_requests.len().min(self.textures.prefetch_slots());
        if count > 0 {
            self.textures.prefetch_request(&self.warm_requests.as_slice()[..count]);
            self.warm_uploads.extend(self.warm_requests.by_ref().take(count));
        }
    }

    pub fn warm_time_allowed(budget_us: u64, elapsed: std::time::Duration) -> bool {
        budget_us > 0 && elapsed.as_micros() < u128::from(budget_us)
    }

    pub fn warm_bytes_allowed(max_bytes: usize, bytes: usize) -> bool {
        bytes <= max_bytes
    }

    pub fn warm_one_texture(&mut self) {
        self.refill_warm_requests();
        let Some(key) = self.warm_uploads.pop_front() else {
            return;
        };
        if self.gpu.gpu_textures.asset_id(&key).is_some() {
            return;
        }
        if self.textures.try_promote_for_upload(&key) {
            let within_budget = self.textures.resolve_shared(&key).map_or(true, |texture| {
                Self::warm_bytes_allowed(self.tuning.warm_upload_max_bytes, texture.rgba.len())
            });
            if !within_budget {
                log::debug!(target:"yu-render", "warm upload skipped: byte budget exceeded");
                return;
            }
            if let Err(error) = self
                .gpu
                .gpu_textures
                .ensure_asset(&self.gpu.ctx, &mut self.textures, &key)
            {
                log::debug!(target:"yu-render", "warm upload skipped: {error}");
            }
        } else if self.textures.prefetch_pending(&key) {
            self.warm_uploads.push_back(key);
        }
    }

    pub fn prefetch_enabled(&self) -> bool {
        self.textures.prefetch_enabled()
    }

    pub fn set_glyph_sheet(&mut self, bytes: yu_font::SheetBytes) -> Result<(), String> {
        self.text.borrow_mut().set_glyph_sheet(bytes)
    }

    pub fn prefetch_text(&mut self, texts: &[Vec<u8>], style: &yu_gfx::TextStyle) -> usize {
        self.text.borrow_mut().prefetch_text(texts, style)
    }

    pub fn prefetch_text_page(&mut self, bytes: &[u8], style: &yu_gfx::TextStyle) -> usize {
        self.text.borrow_mut().prefetch_text_page(bytes, style)
    }

    #[must_use]
    pub fn glyph_store_len(&self) -> usize {
        self.text.borrow().glyph_store_len()
    }

    pub fn set_defer_snapshots(&mut self, enabled: bool) {
        self.gpu.targets.set_defer_enabled(enabled);
    }

    pub fn refresh_snapshot_registry(&self) {
        let rev = self.gpu.targets.snapshot_rev();
        if self.snapshot_registry_rev.get() == rev {
            return;
        }
        *self.snapshot_registry.borrow_mut() = self.gpu.targets.snapshot_refs();
        self.snapshot_registry_rev.set(rev);
    }

    pub fn snapshot_source(&self) -> Box<dyn crate::core::SnapshotSource> {
        Box::new(WgpuSnapshotSource {
            ctx: self.gpu.ctx.clone(),
            readback: readback::ReadbackCache::new(),
            registry: Rc::clone(&self.snapshot_registry),
            screen_surface: Rc::clone(&self.screen_surface),
        })
    }

    pub fn warm_text(&mut self) {
        let _ = self.text.borrow_mut().warm();
    }

    pub fn textures(&self) -> &TextureStore {
        &self.textures
    }

    pub fn textures_mut(&mut self) -> &mut TextureStore {
        &mut self.textures
    }

    pub fn asset_cached(&self, key: &[u8]) -> bool {
        self.textures.cached(key)
    }

    pub fn total_draw_calls(&self) -> u64 {
        self.total_draw_calls
    }
}
