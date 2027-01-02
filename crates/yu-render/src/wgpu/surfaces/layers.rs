mod content;
mod pool;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::sync::atomic::AtomicU64;
use std::sync::atomic::Ordering;

use yu_gfx::LayerId;

use crate::wgpu::surfaces::GpuPixels;
use crate::wgpu::surfaces::LayerState;
use crate::wgpu::surfaces::SurfaceStats;
use crate::wgpu::surfaces::TexRef;

type ContentTrim = BTreeMap<(u64, u64, i64), Option<(i64, i64, i64, i64)>>;
pub struct LayerSurfaces {
    pub(super) layers: BTreeMap<LayerId, LayerState>,
    pub(super) pool: BTreeMap<(u32, u32), Vec<TexRef>>,
    pub(super) content_trim: ContentTrim,
    pub(super) checked_out: Vec<GpuPixels>,
    pub(super) pending: std::collections::VecDeque<(u64, TexRef)>,
    pub(super) pending_bytes: usize,
    pub(super) submitted: u64,
    pub(super) completed: Arc<AtomicU64>,
    pub(super) frame: u64,
    pub(super) next_revision: u64,
    pub(super) pooled_bytes: usize,
    pub(super) budget: Option<usize>,
    pub(super) stats: SurfaceStats,
    pub(super) retired: Vec<u64>,
    pub(super) peak_live: usize,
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
            budget: None,
            stats: SurfaceStats::default(),
            retired: Vec::new(),
            peak_live: 0,
        }
    }
    pub fn begin_frame(&mut self, frame: u64) {
        self.frame = frame;
        self.stats = SurfaceStats::default();
        self.recycle_completed();
        self.stats.live_surfaces = self.live_textures();
        self.note_live();
    }
    pub fn stats(&self) -> SurfaceStats {
        SurfaceStats {
            pending: self.pending.len(),
            pending_bytes: self.pending_bytes,
            retirement_submitted: self.submitted,
            retirement_completed: self.completed.load(Ordering::Acquire),
            checked_out: self.checked_out.len(),
            checked_out_held: self.checked_out.iter().filter(|tex| tex.strong_count() > 1).count(),
            ..self.stats
        }
    }
    pub(crate) fn stats_mut(&mut self) -> &mut SurfaceStats {
        &mut self.stats
    }
    pub(super) fn next_hash(&mut self) -> u64 {
        let value = self.next_revision;
        self.next_revision = self.next_revision.wrapping_add(1).max(1);
        value
    }
    pub(super) fn live_textures(&self) -> usize {
        self.layers.values().filter(|state| state.content.is_some()).count()
    }

    pub(crate) fn bump_hash(&mut self) -> u64 {
        self.next_hash()
    }
}
