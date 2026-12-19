use std::rc::Rc;

use yu_diag::Diag;

use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::FROZEN_CACHE_CAP;
use crate::wgpu::textures::FrozenEntry;
use crate::wgpu::textures::MOVIE_SLOTS;
use crate::wgpu::textures::MovieSlot;
use crate::wgpu::textures::cache::TextureCache;
impl TextureCache {
    pub(crate) fn frozen_asset(
        &mut self,
        ctx: &GpuContext,
        store: &mut TextureStore,
        asset: &yu_gfx::FrozenAsset,
    ) -> Result<Rc<TexRef>, Diag> {
        if store.is_current(asset) {
            let id = self.ensure_asset(ctx, store, &asset.key)?;
            return Ok(self.shared(id).expect("resident texture"));
        }
        let pixels = asset.pixels();
        let hash = crate::core::content_hash_rgba(pixels.width, pixels.height, &pixels.rgba);
        let key = (asset.key.to_vec(), hash);
        self.frozen_clock = self.frozen_clock.saturating_add(1);
        let used = self.frozen_clock;
        if let Some(entry) = self.frozen_assets.get_mut(&key) {
            if entry.pixels.width == pixels.width
                && entry.pixels.height == pixels.height
                && entry.pixels.rgba == pixels.rgba
            {
                entry.used = used;
                return Ok(Rc::clone(&entry.texture));
            }
        }
        let started = std::time::Instant::now();
        let id = self.upload(ctx, pixels.width, pixels.height, &pixels.rgba, "frozen asset")?;
        self.asset_upload_us = self
            .asset_upload_us
            .saturating_add(started.elapsed().as_micros() as u64);
        self.asset_upload_bytes = self.asset_upload_bytes.saturating_add(pixels.rgba.len() as u64);
        let texture = self.textures.remove(&id).expect("uploaded frozen texture");
        if self.frozen_assets.len() >= FROZEN_CACHE_CAP {
            let oldest = self
                .frozen_assets
                .iter()
                .min_by_key(|(_, entry)| entry.used)
                .map(|(key, _)| key.clone());
            if let Some(oldest) = oldest {
                self.frozen_assets.remove(&oldest);
            }
        }
        self.frozen_assets.insert(
            key,
            FrozenEntry {
                pixels: Rc::clone(pixels),
                texture: Rc::clone(&texture),
                used,
            },
        );
        Ok(texture)
    }

    pub fn ensure_asset(&mut self, ctx: &GpuContext, store: &mut TextureStore, key: &[u8]) -> Result<u64, Diag> {
        let texture = store.resolve_shared(key)?;
        let generation = store.generation(key).unwrap_or(0);
        let (width, height) = (texture.width, texture.height);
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
                    &texture.rgba,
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
                self.total_upload_bytes = self.total_upload_bytes.saturating_add(texture.rgba.len() as u64);
                self.total_uploads = self.total_uploads.saturating_add(1);
                self.asset_upload_bytes = self.asset_upload_bytes.saturating_add(texture.rgba.len() as u64);
                self.asset_upload_us = self
                    .asset_upload_us
                    .saturating_add(started.elapsed().as_micros() as u64);
                self.asset_ids.insert(key.to_vec(), (id, generation));
                return Ok(id);
            }

            self.asset_texture_ids.remove(&id);
            self.asset_keys.remove(&id);
            self.asset_ids.remove(key);
            self.textures.remove(&id);
        }
        let bytes = texture.rgba.len();
        let started = std::time::Instant::now();
        let uploaded = self.upload(ctx, width, height, &texture.rgba, "asset texture")?;
        let upload_us = started.elapsed().as_micros() as u64;
        self.asset_ids.insert(key.to_vec(), (uploaded, generation));
        self.asset_texture_ids.insert(uploaded);
        self.asset_keys.insert(uploaded, key.to_vec());
        self.asset_upload_bytes = self.asset_upload_bytes.saturating_add(bytes as u64);
        self.asset_upload_us = self.asset_upload_us.saturating_add(upload_us);
        Ok(uploaded)
    }

    pub fn ensure_movie(
        &mut self,
        ctx: &GpuContext,
        store: &mut TextureStore,
        asset: &[u8],
        frame: u32,
    ) -> Result<u64, Diag> {
        let index = (frame as usize) % MOVIE_SLOTS;
        if let Some(slot) = self.movie_slots.get(asset).and_then(|s| s.get(index)) {
            if slot.frame == Some(frame) {
                return Ok(slot.id);
            }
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
                    self.textures.remove(&old);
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

    pub fn ensure_solid_black(&mut self, ctx: &GpuContext) -> Result<u64, Diag> {
        if let Some(id) = self.solid_id {
            return Ok(id);
        }
        let id = self.upload(ctx, 1, 1, &[0, 0, 0, 255], "solid black 1x1")?;
        self.solid_id = Some(id);
        Ok(id)
    }

    pub fn ensure_solid_color(&mut self, ctx: &GpuContext, rgba: [u8; 4]) -> Result<u64, Diag> {
        if let Some(id) = self.solid_fills.get(&rgba) {
            return Ok(*id);
        }
        let id = self.upload(ctx, 1, 1, &rgba, "solid color 1x1")?;
        self.solid_fills.insert(rgba, id);
        Ok(id)
    }
}
