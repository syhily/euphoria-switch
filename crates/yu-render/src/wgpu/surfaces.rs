mod layers;

use std::collections::BTreeMap;
use std::ops::Deref;
use std::ops::DerefMut;
use std::rc::Rc;

pub use layers::LayerSurfaces;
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

#[derive(Clone)]
pub struct Content {
    pub tex: Rc<TexRef>,
    pub uv: [f32; 4],
    pub width: u32,
    pub height: u32,
    pub bilinear: bool,
    pub display: Option<(f64, f64)>,
    pub hash: u64,
}

impl Content {
    pub fn identity(tex: Rc<TexRef>, hash: u64) -> Self {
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
    retry_prefix: Option<(u64, usize, Content)>,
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
        self.retry_prefix = None;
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
    pub snapshot_deduped: u64,
    pub snapshots_deferred: u64,
    pub dead_writes: u64,
    pub transitions_elided: u64,
    pub surface_passes: u64,
    pub merge_pixels: u64,
    pub merge_patch_draws: u64,
    pub blits: u64,
    pub reused_layers: u64,
    pub materialized: u64,
    pub cpu_fallbacks: u64,
    pub live_surfaces: usize,
    pub live_bytes: usize,
    pub pooled: usize,
    pub pooled_bytes: usize,
    pub pending: usize,
    pub pending_bytes: usize,
    pub retirement_submitted: u64,
    pub retirement_completed: u64,
    pub last_recycled: u64,
    pub alias_hits: u64,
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
const MAX_SURFACE_BYTES: usize = 32 * 1024 * 1024;
#[cfg(not(target_os = "horizon"))]
const MAX_SURFACE_BYTES: usize = 128 * 1024 * 1024;
#[cfg(target_os = "horizon")]
const MAX_SURFACE_TOTAL_BYTES: usize = 192 * 1024 * 1024;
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

    pub(crate) fn clear_base(&mut self, id: &LayerId) {
        self.bases.remove(id);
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
