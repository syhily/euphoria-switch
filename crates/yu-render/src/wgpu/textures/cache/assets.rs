use yu_diag::Diag;
use yu_gfx::HoldKind;

use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::surfaces::GpuPixels;
use crate::wgpu::textures::FROZEN_CACHE_CAP;
use crate::wgpu::textures::FrozenEntry;
use crate::wgpu::textures::MOVIE_SLOTS;
use crate::wgpu::textures::MovieSlot;
use crate::wgpu::textures::cache::TextureCache;

impl TextureCache {
    pub(crate) fn cached_frozen(&mut self, asset: &yu_gfx::FrozenAsset) -> Option<GpuPixels> {
        let key = asset.storage_identity();
        let (used, texture) = {
            let entry = self.frozen_assets.get(&key)?;
            if !entry.source.matches(asset) {
                return None;
            }
            let texture = entry.texture.upgrade_as(HoldKind::Cache)?;
            (entry.used, texture)
        };
        self.frozen_lru.remove(&(used, key));
        self.frozen_clock = self.frozen_clock.saturating_add(1);
        if let Some(entry) = self.frozen_assets.get_mut(&key) {
            entry.used = self.frozen_clock;
            self.frozen_lru.insert((self.frozen_clock, key));
        }
        Some(texture)
    }

    fn evict_frozen_room(&mut self) {
        let dead: Vec<(u64, usize)> = self
            .frozen_assets
            .iter()
            .filter(|(_, entry)| !entry.source.is_alive() || entry.texture.strong_count() == 0)
            .map(|(&key, entry)| (entry.used, key))
            .collect();
        for (used, key) in dead {
            self.frozen_lru.remove(&(used, key));
            self.frozen_assets.remove(&key);
        }
        while self.frozen_assets.len() >= FROZEN_CACHE_CAP {
            let Some(&lru_entry) = self.frozen_lru.iter().next() else {
                break;
            };
            self.frozen_lru.remove(&lru_entry);
            self.frozen_assets.remove(&lru_entry.1);
        }
    }

    pub(crate) fn insert_frozen_gpu(&mut self, asset: &yu_gfx::FrozenAsset, texture: &GpuPixels) {
        let key = asset.storage_identity();
        self.frozen_clock = self.frozen_clock.saturating_add(1);
        let used = self.frozen_clock;
        self.evict_frozen_room();
        if let Some(old) = self.frozen_assets.insert(
            key,
            FrozenEntry {
                source: asset.weak_storage_handle(),
                texture: texture.weak(),
                used,
            },
        ) {
            self.frozen_lru.remove(&(old.used, key));
        }
        self.frozen_lru.insert((used, key));
    }

    pub(crate) fn frozen_asset(&mut self, ctx: &GpuContext, asset: &yu_gfx::FrozenAsset) -> Result<GpuPixels, Diag> {
        let key = asset.storage_identity();
        self.frozen_clock = self.frozen_clock.saturating_add(1);
        let used = self.frozen_clock;
        if let Some(cached) = self.cached_frozen(asset) {
            return Ok(cached);
        }
        let pixels = asset.read_pixels(HoldKind::Readback)?;
        let started = std::time::Instant::now();
        let id = self.upload(
            ctx,
            pixels.get().width,
            pixels.get().height,
            &pixels.get().rgba,
            "frozen asset",
        )?;
        self.asset_upload_us = self
            .asset_upload_us
            .saturating_add(started.elapsed().as_micros() as u64);
        self.asset_upload_bytes = self.asset_upload_bytes.saturating_add(pixels.bytes() as u64);
        let texture = self.textures.remove(&id).expect("uploaded frozen texture");
        self.evict_frozen_room();
        if let Some(old) = self.frozen_assets.insert(
            key,
            FrozenEntry {
                source: asset.weak_storage_handle(),
                texture: texture.weak(),
                used,
            },
        ) {
            self.frozen_lru.remove(&(old.used, key));
        }
        self.frozen_lru.insert((used, key));
        Ok(texture)
    }

    pub(crate) fn ensure_asset(&mut self, ctx: &GpuContext, store: &mut TextureStore, key: &[u8]) -> Result<u64, Diag> {
        let texture = store.resolve_shared(key, HoldKind::Readback)?;
        let generation = store.generation(key).unwrap_or(0);
        let (width, height) = (texture.get().width, texture.get().height);
        if let Some((id, cached)) = self.asset_ids.get(key).copied() {
            if cached == generation {
                return Ok(id);
            }

            if self.can_overwrite(id, width, height) {
                let started = std::time::Instant::now();
                let entry = self.textures.get(&id).expect("checked above");
                let upload = wgpu::TexelCopyTextureInfo {
                    texture: &entry.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                };
                ctx.queue.write_texture(
                    upload,
                    &texture.get().rgba,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width * 4),
                        rows_per_image: Some(height),
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
                self.total_upload_bytes = self.total_upload_bytes.saturating_add(texture.bytes() as u64);
                self.total_uploads = self.total_uploads.saturating_add(1);
                self.asset_upload_bytes = self.asset_upload_bytes.saturating_add(texture.bytes() as u64);
                self.asset_upload_us = self
                    .asset_upload_us
                    .saturating_add(started.elapsed().as_micros() as u64);
                self.asset_ids.insert(key.to_vec(), (id, generation));
                self.bump(id);
                return Ok(id);
            }

            self.asset_texture_ids.remove(&id);
            self.asset_keys.remove(&id);
            self.asset_ids.remove(key);
            self.retire(id);
        }
        let bytes = texture.bytes();
        let started = std::time::Instant::now();
        let uploaded = self.upload(ctx, width, height, &texture.get().rgba, "asset texture")?;
        let upload_us = started.elapsed().as_micros() as u64;
        self.asset_ids.insert(key.to_vec(), (uploaded, generation));
        self.asset_texture_ids.insert(uploaded);
        self.asset_keys.insert(uploaded, key.to_vec());
        self.asset_upload_bytes = self.asset_upload_bytes.saturating_add(bytes as u64);
        self.asset_upload_us = self.asset_upload_us.saturating_add(upload_us);
        Ok(uploaded)
    }

    pub(crate) fn ensure_movie(
        &mut self,
        ctx: &GpuContext,
        store: &mut TextureStore,
        asset: &[u8],
        frame: u32,
    ) -> Result<u64, Diag> {
        let index = (frame as usize) % MOVIE_SLOTS;
        if let Some(slot) = self.movie_slots.get(asset).and_then(|s| s.get(index))
            && slot.frame == Some(frame)
        {
            return Ok(slot.id);
        }
        let pixels = store.resolve_movie(asset, frame)?;
        let (width, height, bytes) = (pixels.width, pixels.height, pixels.rgba.as_slice());
        let reusable = self
            .movie_slots
            .get(asset)
            .and_then(|s| s.get(index))
            .filter(|s| s.width == width && s.height == height && self.can_overwrite(s.id, width, height))
            .map(|s| s.id);
        let id = match reusable {
            Some(id) => {
                let texture = self.textures.get(&id).expect("movie slot texture tracked");
                let upload = wgpu::TexelCopyTextureInfo {
                    texture: &texture.texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                };
                ctx.queue.write_texture(
                    upload,
                    bytes,
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(width * 4),
                        rows_per_image: Some(height),
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
                self.bump(id);
                id
            }
            None => {
                let new_id = self.upload(ctx, width, height, bytes, "movie frame")?;
                self.total_upload_bytes = self.total_upload_bytes.saturating_add(bytes.len() as u64);
                if let Some(old) = self
                    .movie_slots
                    .get(asset)
                    .and_then(|s| s.get(index))
                    .filter(|s| s.id != 0 && s.id != new_id)
                    .map(|s| s.id)
                {
                    self.retire(old);
                }
                new_id
            }
        };
        let slots = self.movie_slots.entry(asset.to_vec()).or_default();
        while slots.len() <= index {
            slots.push(MovieSlot::default());
        }
        slots[index] = MovieSlot {
            frame: Some(frame),
            id,
            width,
            height,
        };
        Ok(id)
    }

    pub(crate) fn ensure_solid_black(&mut self, ctx: &GpuContext) -> Result<u64, Diag> {
        if let Some(id) = self.solid_id {
            return Ok(id);
        }
        let id = self.upload(ctx, 1, 1, &[0, 0, 0, 255], "solid black 1x1")?;
        self.solid_id = Some(id);
        Ok(id)
    }

    pub(crate) fn ensure_solid_color(&mut self, ctx: &GpuContext, rgba: [u8; 4]) -> Result<u64, Diag> {
        if let Some(id) = self.solid_fills.get(&rgba) {
            return Ok(*id);
        }
        let id = self.upload(ctx, 1, 1, &rgba, "solid color 1x1")?;
        self.solid_fills.insert(rgba, id);
        Ok(id)
    }
}
