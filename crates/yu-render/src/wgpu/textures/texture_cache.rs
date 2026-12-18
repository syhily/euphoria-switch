use super::*;

pub struct TextureCache {
    pub(super) textures: BTreeMap<u64, Rc<GpuTexture>>,

    pub(super) asset_ids: BTreeMap<Vec<u8>, (u64, u64)>,

    pub(super) asset_texture_ids: std::collections::BTreeSet<u64>,

    pub(super) asset_keys: BTreeMap<u64, Vec<u8>>,

    pub(super) movie_slots: BTreeMap<Vec<u8>, Vec<MovieSlot>>,
    pub(super) solid_id: Option<u64>,

    pub(super) solid_fills: BTreeMap<[u8; 4], u64>,
    pub(super) frozen_assets: BTreeMap<(Vec<u8>, u64), FrozenEntry>,
    pub(super) frozen_clock: u64,

    pub total_upload_bytes: u64,

    pub asset_upload_bytes: u64,
    pub asset_upload_us: u64,

    pub total_uploads: u64,

    pub(super) asset_timing: bool,
}

impl TextureCache {
    pub fn new() -> Self {
        Self {
            textures: BTreeMap::new(),
            asset_ids: BTreeMap::new(),
            asset_texture_ids: std::collections::BTreeSet::new(),
            asset_keys: BTreeMap::new(),
            movie_slots: BTreeMap::new(),
            solid_id: None,
            solid_fills: BTreeMap::new(),
            frozen_assets: BTreeMap::new(),
            frozen_clock: 0,
            total_upload_bytes: 0,
            asset_upload_bytes: 0,
            asset_upload_us: 0,
            total_uploads: 0,
            asset_timing: false,
        }
    }

    pub fn set_asset_timing(&mut self, enabled: bool) {
        self.asset_timing = enabled;
    }

    pub fn cached_textures(&self) -> usize {
        self.textures.len()
    }

    pub fn release_evicted(
        &mut self,
        keys: &[Vec<u8>],
        pipelines: &mut crate::wgpu::pipelines::PipelineCache,
    ) -> usize {
        let mut released = 0usize;
        for key in keys {
            let Some((id, _)) = self.asset_ids.remove(key) else {
                continue;
            };
            self.asset_texture_ids.remove(&id);
            self.asset_keys.remove(&id);

            if self.textures.remove(&id).is_some() {
                pipelines.forget_texture(id);
                released += 1;
            }
        }
        released
    }

    pub fn get(&self, id: u64) -> Option<&GpuTexture> {
        self.textures.get(&id).map(Rc::as_ref)
    }

    pub(crate) fn shared(&self, id: u64) -> Option<Rc<TexRef>> {
        self.textures.get(&id).cloned()
    }

    pub(super) fn can_overwrite(&self, id: u64, width: u32, height: u32) -> bool {
        self.textures.get(&id).is_some_and(|entry| {
            Rc::strong_count(entry) == 1 && entry.width == width && entry.height == height
        })
    }

    pub fn asset_id(&self, key: &[u8]) -> Option<u64> {
        self.asset_ids.get(key).map(|(id, _)| *id)
    }

    pub fn asset_key_for_id(&self, id: u64) -> Option<&[u8]> {
        self.asset_keys.get(&id).map(Vec::as_slice)
    }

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
                if self.asset_timing {
                    log::warn!(
                        target: "yu-render",
                        "[asset] frozen cache hit key={} size={}x{} hash={hash:016x}",
                        String::from_utf8_lossy(&asset.key),
                        pixels.width,
                        pixels.height,
                    );
                }
                return Ok(Rc::clone(&entry.texture));
            }
        }
        if self.asset_timing {
            log::warn!(
                target: "yu-render",
                "[asset] frozen upload key={} size={}x{} bytes={} hash={hash:016x}",
                String::from_utf8_lossy(&asset.key),
                pixels.width,
                pixels.height,
                pixels.rgba.len(),
            );
        }
        let started = std::time::Instant::now();
        let id = self.upload(
            ctx,
            pixels.width,
            pixels.height,
            &pixels.rgba,
            "frozen asset",
        )?;
        self.asset_upload_us = self
            .asset_upload_us
            .saturating_add(started.elapsed().as_micros() as u64);
        self.asset_upload_bytes = self
            .asset_upload_bytes
            .saturating_add(pixels.rgba.len() as u64);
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

    pub fn ensure_asset(
        &mut self,
        ctx: &GpuContext,
        store: &mut TextureStore,
        key: &[u8],
    ) -> Result<u64, Diag> {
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
                self.total_upload_bytes = self
                    .total_upload_bytes
                    .saturating_add(texture.rgba.len() as u64);
                self.total_uploads = self.total_uploads.saturating_add(1);
                self.asset_upload_bytes = self
                    .asset_upload_bytes
                    .saturating_add(texture.rgba.len() as u64);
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
        if self.asset_timing {
            log::warn!(
                target: "yu-render",
                "[asset] upload key={} size={}x{} bytes={} upload={}us",
                String::from_utf8_lossy(key),
                width,
                height,
                bytes,
                upload_us
            );
        }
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
            .filter(|s| {
                s.width == width && s.height == height && self.can_overwrite(s.id, width, height)
            })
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
                self.total_upload_bytes =
                    self.total_upload_bytes.saturating_add(bytes.len() as u64);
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

    pub(crate) fn upload(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        rgba: &[u8],
        label: &str,
    ) -> Result<u64, Diag> {
        let expected = (width as usize)
            .checked_mul(height as usize)
            .and_then(|pixels| pixels.checked_mul(4))
            .ok_or_else(|| {
                Diag::fatal(code::LIMIT, yu_diag::Boundary::Platform)
                    .with_detail(format!("{label} size {width}x{height} overflows usize"))
            })?;
        if rgba.len() != expected {
            return Err(
                Diag::fatal(code::TARGET, yu_diag::Boundary::Platform).with_detail(format!(
                    "{label} byte count {} disagrees with {width}x{height}x4={expected}",
                    rgba.len()
                )),
            );
        }
        ctx.check_dimensions(width, height, label)?;

        let descriptor = wgpu::TextureDescriptor {
            texture_binding_view_dimension: None,
            label: Some(label),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: TARGET_FORMAT,
            usage: wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        };
        let texture = ctx.checked_oom(&format!("{label} {width}x{height}"), || {
            use wgpu::util::DeviceExt as _;
            ctx.device.create_texture_with_data(
                &ctx.queue,
                &descriptor,
                wgpu::util::TextureDataOrder::LayerMajor,
                rgba,
            )
        })?;
        let view = texture.create_view(&wgpu::TextureViewDescriptor::default());

        let id = allocate_texture_id();
        self.textures.insert(
            id,
            Rc::new(GpuTexture {
                id,
                width,
                height,
                texture,
                view,
            }),
        );
        self.total_upload_bytes += rgba.len() as u64;
        self.total_uploads += 1;
        Ok(id)
    }

    pub(super) fn is_pinned(&self, id: u64) -> bool {
        self.solid_id == Some(id) || self.asset_texture_ids.contains(&id)
    }

    pub fn live_texture_ids(&self, out: &mut BTreeSet<u64>) {
        out.extend(self.textures.keys().copied());
        out.extend(self.frozen_assets.values().map(|entry| entry.texture.id));
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for tex in self
            .textures
            .values()
            .chain(self.frozen_assets.values().map(|entry| &entry.texture))
        {
            visit(tex.id, tex.bytes());
        }
    }

    pub fn remove(&mut self, id: u64, pipelines: &mut PipelineCache) {
        if self.is_pinned(id) {
            return;
        }
        if self.textures.remove(&id).is_some() {
            pipelines.forget_texture(id);
        }
    }

    pub fn clear_transient(&mut self, pipelines: &mut PipelineCache) {
        self.solid_fills.clear();
        for entry in self.frozen_assets.values() {
            pipelines.forget_texture(entry.texture.id);
        }
        self.frozen_assets.clear();
        self.movie_slots.clear();
        let stale: Vec<u64> = self
            .textures
            .keys()
            .filter(|id| !self.is_pinned(**id))
            .copied()
            .collect();
        for id in stale {
            if self.textures.remove(&id).is_some() {
                pipelines.forget_texture(id);
            }
        }
    }
}

impl Default for TextureCache {
    fn default() -> Self {
        Self::new()
    }
}
