mod content;
mod pool;
use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use yu_gfx::LayerId;

use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::surfaces::LayerState;
use crate::wgpu::surfaces::MAX_SURFACE_BYTES;
use crate::wgpu::surfaces::MAX_SURFACE_TOTAL_BYTES;
use crate::wgpu::surfaces::POOL_MAX_BYTES;
use crate::wgpu::surfaces::POOL_MAX_TEXTURE_BYTES;
use crate::wgpu::surfaces::POOL_PER_SIZE;
use crate::wgpu::surfaces::SurfaceStats;
use crate::wgpu::surfaces::TexRef;

type ContentTrim = BTreeMap<(u64, u64, i64), Option<(i64, i64, i64, i64)>>;
pub struct LayerSurfaces {
    pub(super) layers: BTreeMap<LayerId, LayerState>,
    pub(super) pool: BTreeMap<(u32, u32), Vec<Rc<TexRef>>>,
    pub(super) content_trim: ContentTrim,
    pub(super) checked_out: Vec<Rc<TexRef>>,
    pub(super) pending: std::collections::VecDeque<(u64, Rc<TexRef>)>,
    pub(super) pending_bytes: usize,
    pub(super) submitted: u64,
    pub(super) completed: Arc<AtomicU64>,
    pub(super) frame: u64,
    pub(super) next_revision: u64,
    pub(super) pooled_bytes: usize,
    pub(super) dropped_pooled: u64,
    pub(super) stats: SurfaceStats,
    pub(super) diffusion_blocks: u32,
}
impl Default for LayerSurfaces {
    fn default() -> Self {
        Self::new()
    }
}
impl LayerSurfaces {
    pub fn new() -> Self {
        Self {
            layers: BTreeMap::new(),
            pool: BTreeMap::new(),
            content_trim: BTreeMap::new(),
            checked_out: Vec::new(),
            pending: Default::default(),
            pending_bytes: 0,
            submitted: 0,
            completed: Arc::default(),
            frame: 0,
            next_revision: 1,
            pooled_bytes: 0,
            dropped_pooled: 0,
            stats: SurfaceStats::default(),
            diffusion_blocks: 0,
        }
    }
    pub fn begin_frame(&mut self, frame: u64) {
        self.frame = frame;
        self.stats = SurfaceStats::default();
        let completed = self.completed.load(Ordering::Acquire);
        let limit = self.pending.len();
        for _ in 0..limit {
            let Some((serial, tex)) = self.pending.front() else {
                break;
            };
            if *serial > completed {
                break;
            }
            let serial = *serial;
            if Rc::strong_count(tex) != 1 {
                self.pending.rotate_left(1);
                continue;
            }
            let (_, tex) = self.pending.pop_front().expect("front checked above");
            self.pending_bytes -= tex.bytes();
            self.recycle(serial, tex);
        }
        self.stats.live_surfaces = self.live_textures();
    }
    pub fn stats(&self) -> SurfaceStats {
        SurfaceStats {
            pending: self.pending.len(),
            pending_bytes: self.pending_bytes,
            retirement_submitted: self.submitted,
            retirement_completed: self.completed.load(Ordering::Acquire),
            ..self.stats
        }
    }
    pub fn stats_mut(&mut self) -> &mut SurfaceStats {
        &mut self.stats
    }
    pub fn diffusion_blocks(&self) -> u32 {
        self.diffusion_blocks
    }
    pub fn advance_diffusion_blocks(&mut self, blocks: u32) {
        self.diffusion_blocks = self.diffusion_blocks.saturating_add(blocks);
    }
    pub fn note_reused_layer(&mut self) {
        self.stats.reused_layers += 1;
    }
    pub fn note_alias_hit(&mut self) {
        self.stats.alias_hits += 1;
    }
    pub fn note_cpu_fallback(&mut self) {
        self.stats.cpu_fallbacks += 1;
    }
    pub(super) fn next_hash(&mut self) -> u64 {
        let value = self.next_revision;
        self.next_revision = self.next_revision.wrapping_add(1).max(1);
        value
    }
    pub(super) fn live_textures(&self) -> usize {
        self.layers.values().filter(|state| state.content.is_some()).count()
    }
    pub fn live_bytes(&self) -> usize {
        self.layers
            .values()
            .map(|state| {
                let current = state.content.as_ref();
                let retry_bytes = state.retry_prefix.as_ref().map_or(0, |(_, _, saved)| {
                    if current.is_some_and(|c| c.tex.id == saved.tex.id) {
                        0
                    } else {
                        saved.tex.bytes()
                    }
                });
                current.map_or(0, |c| c.tex.bytes()) + retry_bytes
            })
            .sum()
    }
    pub fn total_bytes(&self) -> usize {
        self.live_bytes() + self.pooled_bytes + self.pending_bytes
    }
    pub fn dropped_pooled(&self) -> u64 {
        self.dropped_pooled
    }
    pub fn compose_uv(inner: [f32; 4], outer: [f32; 4]) -> [f32; 4] {
        [
            inner[0] + outer[0] * (inner[2] - inner[0]),
            inner[1] + outer[1] * (inner[3] - inner[1]),
            inner[0] + outer[2] * (inner[2] - inner[0]),
            inner[1] + outer[3] * (inner[3] - inner[1]),
        ]
    }
    pub fn bump_hash(&mut self) -> u64 {
        self.next_hash()
    }
}
