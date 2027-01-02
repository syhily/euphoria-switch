mod assets;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::rc::Rc;

use yu_diag::Diag;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::LIMIT;
use crate::wgpu::device::TARGET;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::FrozenEntry;
use crate::wgpu::textures::GpuTexture;
use crate::wgpu::textures::MovieSlot;
use crate::wgpu::textures::allocate_texture_id;

pub struct TextureCache {
    pub(super) textures: rustc_hash::FxHashMap<u64, Rc<GpuTexture>>,
    pub(super) asset_ids: BTreeMap<Vec<u8>, (u64, u64)>,
    pub(super) asset_texture_ids: std::collections::BTreeSet<u64>,
    pub(super) asset_keys: rustc_hash::FxHashMap<u64, Vec<u8>>,
    pub(super) movie_slots: BTreeMap<Vec<u8>, Vec<MovieSlot>>,
    pub(super) solid_id: Option<u64>,
    pub(super) solid_fills: BTreeMap<[u8; 4], u64>,
    pub(super) versions: rustc_hash::FxHashMap<u64, u64>,
    pub(super) frozen_assets: rustc_hash::FxHashMap<usize, FrozenEntry>,
    pub(super) frozen_lru: BTreeSet<(u64, usize)>,
    pub(super) frozen_clock: u64,
    pub(super) idle_textures: BTreeMap<(u32, u32), Vec<(wgpu::Texture, wgpu::TextureView)>>,
    pub(super) idle_texture_bytes: usize,
    pub(super) idle_budget: usize,
    pub(super) retired: Vec<u64>,
    pub total_upload_bytes: u64,
    pub asset_upload_bytes: u64,
    pub asset_upload_us: u64,
    pub total_uploads: u64,
}

impl TextureCache {
    pub fn new() -> Self {
        Self {
            textures: rustc_hash::FxHashMap::default(),
            asset_ids: BTreeMap::new(),
            asset_texture_ids: std::collections::BTreeSet::new(),
            asset_keys: rustc_hash::FxHashMap::default(),
            movie_slots: BTreeMap::new(),
            solid_id: None,
            solid_fills: BTreeMap::new(),
            versions: rustc_hash::FxHashMap::default(),
            frozen_assets: rustc_hash::FxHashMap::default(),
            frozen_lru: BTreeSet::new(),
            frozen_clock: 0,
            idle_textures: BTreeMap::new(),
            idle_texture_bytes: 0,
            idle_budget: crate::wgpu::textures::IDLE_TEXTURE_POOL_MAX_BYTES,
            retired: Vec::new(),
            total_upload_bytes: 0,
            asset_upload_bytes: 0,
            asset_upload_us: 0,
            total_uploads: 0,
        }
    }

    pub(crate) fn holds_texture(&self, id: u64) -> Vec<&'static str> {
        let mut holders = Vec::new();
        if self.textures.contains_key(&id) {
            holders.push("textures.cache");
        }
        if self
            .frozen_assets
            .values()
            .any(|entry| entry.texture.upgrade().is_some_and(|texture| texture.id == id))
        {
            holders.push("textures.frozen");
        }
        holders
    }

    pub(crate) fn idle_budget(&self) -> usize {
        self.idle_budget
    }

    pub(crate) fn set_idle_budget(&mut self, bytes: usize) {
        self.idle_budget = bytes;
        while self.idle_texture_bytes > bytes {
            let largest = self
                .idle_textures
                .iter()
                .filter(|(_, list)| !list.is_empty())
                .max_by_key(|((width, height), _)| width * height)
                .map(|(key, _)| *key);
            let Some(key) = largest else {
                break;
            };
            let Some(list) = self.idle_textures.get_mut(&key) else {
                break;
            };
            let Some(_) = list.pop() else {
                break;
            };
            self.idle_texture_bytes = self
                .idle_texture_bytes
                .saturating_sub(key.0 as usize * key.1 as usize * 4);
            if list.is_empty() {
                self.idle_textures.remove(&key);
            }
        }
    }

    pub(crate) fn cached_textures(&self) -> usize {
        self.textures.len()
    }

    pub(crate) fn live_bytes(&self) -> usize {
        self.textures.values().map(|texture| texture.bytes()).sum::<usize>() + self.idle_texture_bytes
    }

    pub(crate) fn bump(&mut self, id: u64) {
        *self.versions.entry(id).or_insert(0) += 1;
    }

    pub(crate) fn version(&self, id: u64) -> u64 {
        self.versions.get(&id).copied().unwrap_or(0)
    }

    pub(crate) fn retain_versions(&mut self, live: &BTreeSet<u64>) {
        self.versions.retain(|id, _| live.contains(id));
    }

    pub(crate) fn release_evicted(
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
            if self.retire(id) {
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
        self.textures
            .get(&id)
            .is_some_and(|entry| Rc::strong_count(entry) == 1 && entry.width == width && entry.height == height)
    }

    pub fn asset_id(&self, key: &[u8]) -> Option<u64> {
        self.asset_ids.get(key).map(|(id, _)| *id)
    }

    pub(super) fn recycle_texture(&mut self, tex: Rc<GpuTexture>) {
        let Ok(owned) = Rc::try_unwrap(tex) else {
            return;
        };
        let (width, height) = (owned.width, owned.height);
        if width == 0 || height == 0 {
            return;
        }
        let bytes = (width as usize) * (height as usize) * 4;
        if self.idle_texture_bytes + bytes > self.idle_budget {
            return;
        }
        let slot = self.idle_textures.entry((width, height)).or_default();
        if slot.len() >= crate::wgpu::textures::IDLE_TEXTURE_POOL_PER_SIZE {
            return;
        }
        self.idle_texture_bytes += bytes;
        slot.push((owned.texture, owned.view));
    }

    fn take_idle_texture(&mut self, width: u32, height: u32) -> Option<(wgpu::Texture, wgpu::TextureView)> {
        let bytes = (width as usize) * (height as usize) * 4;
        let list = self.idle_textures.get_mut(&(width, height))?;
        let found = list.pop();
        if list.is_empty() {
            self.idle_textures.remove(&(width, height));
        }
        if found.is_some() {
            self.idle_texture_bytes = self.idle_texture_bytes.saturating_sub(bytes);
        }
        found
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
                Diag::fatal(LIMIT, yu_diag::Boundary::Platform)
                    .with_detail(format!("{label} size {width}x{height} overflows usize"))
            })?;
        if rgba.len() != expected {
            return Err(Diag::fatal(TARGET, yu_diag::Boundary::Platform).with_detail(format!(
                "{label} byte count {} disagrees with {width}x{height}x4={expected}",
                rgba.len()
            )));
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
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        };
        let (texture, view) = if let Some((texture, view)) = self.take_idle_texture(width, height) {
            ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &texture,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                rgba,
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
            (texture, view)
        } else {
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
            (texture, view)
        };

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

    pub(crate) fn clear_texture(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        label: &str,
    ) -> Result<u64, Diag> {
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
            usage: wgpu::TextureUsages::RENDER_ATTACHMENT
                | wgpu::TextureUsages::TEXTURE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        };
        let texture = ctx.checked_oom(&format!("{label} {width}x{height}"), || {
            ctx.device.create_texture(&descriptor)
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
        Ok(id)
    }

    pub(super) fn is_pinned(&self, id: u64) -> bool {
        self.solid_id == Some(id) || self.asset_texture_ids.contains(&id)
    }

    pub(crate) fn live_texture_ids(&self, out: &mut BTreeSet<u64>) {
        self.visit_textures(&mut |id, _| {
            out.insert(id);
        });
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for texture in self.textures.values() {
            visit(texture.id, texture.bytes());
        }
        for entry in self.frozen_assets.values() {
            if let Some(tex) = entry.texture.upgrade() {
                visit(tex.id, tex.bytes());
            }
        }
    }

    pub(crate) fn idle_pool(&self) -> (usize, usize) {
        (self.idle_textures.values().map(Vec::len).sum(), self.idle_texture_bytes)
    }

    pub fn remove(&mut self, id: u64, pipelines: &mut PipelineCache) {
        if self.is_pinned(id) {
            return;
        }
        if self.retire(id) {
            pipelines.forget_texture(id);
        }
    }

    pub(super) fn retire(&mut self, id: u64) -> bool {
        let Some(tex) = self.textures.remove(&id) else {
            return false;
        };
        self.recycle_texture(tex);
        self.retired.push(id);
        true
    }

    pub(crate) fn take_retired(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.retired)
    }

    pub(crate) fn clear_transient(&mut self, pipelines: &mut PipelineCache) {
        self.solid_fills.clear();
        for (key, entry) in std::mem::take(&mut self.frozen_assets) {
            self.frozen_lru.remove(&(entry.used, key));
            if let Some(texture) = entry.texture.upgrade() {
                pipelines.forget_texture(texture.id);
                self.recycle_texture(texture);
            }
        }
        self.frozen_lru.clear();
        self.movie_slots.clear();
        let stale: Vec<u64> = self
            .textures
            .keys()
            .filter(|id| !self.is_pinned(**id))
            .copied()
            .collect();
        for id in stale {
            if self.retire(id) {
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
