mod assets;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::rc::Rc;

use yu_diag::Diag;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::FrozenEntry;
use crate::wgpu::textures::GpuTexture;
use crate::wgpu::textures::MovieSlot;
use crate::wgpu::textures::allocate_texture_id;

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
        }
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
        self.textures
            .get(&id)
            .is_some_and(|entry| Rc::strong_count(entry) == 1 && entry.width == width && entry.height == height)
    }

    pub fn asset_id(&self, key: &[u8]) -> Option<u64> {
        self.asset_ids.get(key).map(|(id, _)| *id)
    }

    pub fn asset_key_for_id(&self, id: u64) -> Option<&[u8]> {
        self.asset_keys.get(&id).map(Vec::as_slice)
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
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        };
        let texture = ctx.checked_oom(&format!("{label} {width}x{height}"), || {
            use wgpu::util::DeviceExt as _;

            ctx.device
                .create_texture_with_data(&ctx.queue, &descriptor, wgpu::util::TextureDataOrder::LayerMajor, rgba)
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
