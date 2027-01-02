mod layers;
mod pixels;

use std::collections::BTreeMap;
use std::ops::Deref;
use std::ops::DerefMut;

pub use layers::LayerSurfaces;
pub use pixels::GpuPixelHolder;
pub use pixels::GpuPixelRegistry;
pub use pixels::GpuPixels;
pub use pixels::WeakGpuPixels;
#[cfg(debug_assertions)]
pub use pixels::assert_transient_released;
pub use pixels::gpu_pixel_bytes_in;
pub use pixels::gpu_pixel_held_in;
pub use pixels::gpu_pixel_holders_by_id;
pub use pixels::gpu_pixel_holders_of;
pub use pixels::gpu_pixel_live_ids;
pub use pixels::gpu_pixel_registry;
pub use pixels::gpu_pixel_registry_by_id;
#[cfg(feature = "test-support")]
pub use pixels::leak_strong_handle;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::wgpu::textures::RenderTarget;

#[derive(Clone)]
pub struct TexRef {
    pub id: u64,
    pub width: u32,
    pub height: u32,
    pub texture: wgpu::Texture,
    pub view: wgpu::TextureView,
}

impl TexRef {
    pub fn from_target(target: &RenderTarget) -> Self {
        Self {
            id: target.id,
            width: target.width,
            height: target.height,
            texture: target.texture.clone(),
            view: target.view.clone(),
        }
    }

    pub fn bytes(&self) -> usize {
        (self.width as usize) * (self.height as usize) * 4
    }
}

pub struct Content {
    pub tex: GpuPixels,

    pub uv: [f32; 4],

    pub width: u32,

    pub height: u32,

    pub bilinear: bool,

    pub display: Option<(f64, f64)>,

    pub hash: u64,
}

impl Content {
    pub fn shared(&self, kind: yu_gfx::HoldKind) -> Self {
        Self {
            tex: self.tex.share_as(kind),
            uv: self.uv,
            width: self.width,
            height: self.height,
            bilinear: self.bilinear,
            display: self.display,
            hash: self.hash,
        }
    }
}

impl Clone for Content {
    #[track_caller]
    fn clone(&self) -> Self {
        Self {
            tex: self.tex.share(),
            uv: self.uv,
            width: self.width,
            height: self.height,
            bilinear: self.bilinear,
            display: self.display,
            hash: self.hash,
        }
    }
}

impl Content {
    pub fn identity(tex: GpuPixels, hash: u64) -> Self {
        let (width, height) = (tex.width, tex.height);
        Self {
            tex,
            uv: [0.0, 0.0, 1.0, 1.0],
            width,
            height,
            bilinear: false,
            display: None,
            hash,
        }
    }

    pub(crate) fn is_identity(&self) -> bool {
        self.uv == [0.0, 0.0, 1.0, 1.0] && self.width == self.tex.width && self.height == self.tex.height
    }
}

#[derive(Default)]
struct LayerState {
    base: u64,
    applied: Vec<(u64, u64)>,
    content: Option<Content>,
    text_rev: u64,
    text_sig: u64,
    raw_hash: u64,
    raw: Option<Content>,
    last_frame: u64,
}

impl LayerState {
    fn clear(&mut self) {
        self.applied.clear();
        self.content = None;
        self.text_rev = 0;
        self.text_sig = 0;
        self.raw_hash = 0;
        self.raw = None;
    }
}

#[derive(Clone, Copy, Debug, Default)]
pub struct SurfaceStats {
    pub created: u64,
    pub reused: u64,
    pub released: u64,
    pub surface_passes: u64,
    pub blits: u64,
    pub live_surfaces: usize,
    pub checked_out: usize,
    pub checked_out_held: usize,
    pub live_bytes: usize,
    pub pooled: usize,
    pub pooled_bytes: usize,
    pub pending: usize,
    pub pending_bytes: usize,
    pub retirement_submitted: u64,
    pub retirement_completed: u64,
    pub last_recycled: u64,
}

#[cfg(target_os = "horizon")]
const POOL_PER_SIZE: usize = 2;
#[cfg(not(target_os = "horizon"))]
const POOL_PER_SIZE: usize = 4;
#[cfg(target_os = "horizon")]
const POOL_MAX_TEXTURE_BYTES: usize = 8 * 1024 * 1024;
#[cfg(not(target_os = "horizon"))]
const POOL_MAX_TEXTURE_BYTES: usize = 24 * 1024 * 1024;
#[cfg(target_os = "horizon")]
const POOL_MAX_BYTES: usize = 16 * 1024 * 1024;
#[cfg(not(target_os = "horizon"))]
const POOL_MAX_BYTES: usize = 64 * 1024 * 1024;
#[cfg(target_os = "horizon")]
pub(crate) const MAX_SURFACE_BYTES: usize = 32 * 1024 * 1024;
#[cfg(not(target_os = "horizon"))]
pub(crate) const MAX_SURFACE_BYTES: usize = 128 * 1024 * 1024;
#[cfg(target_os = "horizon")]
const MAX_SURFACE_TOTAL_BYTES: usize = crate::wgpu::GpuBudgets::HORIZON.sink_surfaces;
#[cfg(not(target_os = "horizon"))]
const MAX_SURFACE_TOTAL_BYTES: usize = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Default)]
pub(crate) struct Contents {
    map: BTreeMap<LayerId, Content>,
    bases: BTreeMap<LayerId, TextureRef>,
}

impl Contents {
    pub(crate) fn clear_all(&mut self) {
        self.map.clear();
        self.bases.clear();
    }

    pub(crate) fn set_base(&mut self, id: &LayerId, base: TextureRef) {
        self.bases.insert(id.clone(), base);
    }

    pub(crate) fn base_matches(&self, id: &LayerId, base: Option<&TextureRef>) -> bool {
        match base {
            Some(base) => self.bases.get(id).is_none_or(|known| known == base),
            None => true,
        }
    }

    pub(crate) fn for_layer(&self, id: &LayerId, texture: &TextureRef) -> Option<&Content> {
        if !self.base_matches(id, Some(texture)) {
            return None;
        }
        self.map.get(id)
    }
}

impl Deref for Contents {
    type Target = BTreeMap<LayerId, Content>;

    fn deref(&self) -> &Self::Target {
        &self.map
    }
}

impl DerefMut for Contents {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.map
    }
}
