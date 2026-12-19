mod layer_surfaces;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::ops::Deref;
use std::ops::DerefMut;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

pub use layer_surfaces::LayerSurfaces;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::TARGET_FORMAT;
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

    pub fn is_identity(&self) -> bool {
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

const POOL_PER_SIZE: usize = 4;

const POOL_MAX_TEXTURE_BYTES: usize = 24 * 1024 * 1024;

const POOL_MAX_BYTES: usize = 64 * 1024 * 1024;

const MAX_SURFACE_BYTES: usize = 128 * 1024 * 1024;

const MAX_SURFACE_TOTAL_BYTES: usize = 2 * 1024 * 1024 * 1024;

#[derive(Clone, Default)]
pub(crate) struct Contents {
    map: BTreeMap<LayerId, Content>,
    bases: BTreeMap<LayerId, TextureRef>,
}

impl Contents {
    pub fn new() -> Self {
        Self::default()
    }

    pub fn set_base(&mut self, id: &LayerId, base: TextureRef) {
        self.bases.insert(id.clone(), base);
    }

    pub fn base_matches(&self, id: &LayerId, base: Option<&TextureRef>) -> bool {
        match base {
            Some(base) => self.bases.get(id).is_none_or(|known| known == base),
            None => true,
        }
    }

    pub fn for_layer(&self, id: &LayerId, texture: &TextureRef) -> Option<&Content> {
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

fn fnv_mix(hash: &mut u64, value: u64) {
    *hash ^= value;
    *hash = hash.wrapping_mul(0x100_0000_01b3);
}
