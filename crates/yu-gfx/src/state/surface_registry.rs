use std::collections::BTreeMap;
use std::collections::VecDeque;
use std::rc::Rc;

use crate::CopyId;
use crate::FrozenSurface;
use crate::HoldKind;
use crate::LayerId;
use crate::op::CopyKind;
use crate::state::FrozenVersion;
use crate::state::cgact::copy::CopyOffsetPair;
use crate::state::deferred::DeferredCopy;
use crate::state::deferred::DeferredOp;
use crate::surface::SurfaceAuthority;
use crate::surface::SurfaceCommand;
use crate::surface::SurfaceCommandKind;
use crate::surface::SurfaceEntry;
use crate::surface::SurfaceSink;
use crate::surface::SurfaceStats;
use crate::surface::SurfaceVersion;
use crate::surface::command::SurfaceOp;
use crate::surface::composite::set_pixel_warm_ticks;
use crate::surface::pixels::REGISTRY;
use crate::surface::session::SurfaceInput;
use crate::surface::session::SurfaceOutcome;

pub struct SurfaceRegistry {
    pub(super) copy_seq: u64,

    pub frozen_pixels: BTreeMap<CopyId, FrozenVersion>,

    pub(super) gpu_snapshot_budget: usize,

    pub(super) cpu_pixel_cap: usize,

    pub(super) cpu_pinned_budget: Option<usize>,

    pub(super) hot_window: HotWindow,

    pub(super) cpu_warm_ticks: u64,

    pub(super) cpu_pixel_evictions: u64,

    pub(super) surface_edit_on_gpu: std::cell::Cell<bool>,

    pub(super) surfaces: std::cell::RefCell<crate::surface::SurfaceStore>,

    pub(super) deferred_ops: Vec<crate::state::deferred::DeferredOp>,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct PixelTiers {
    pub bytes: usize,

    pub storages: usize,

    pub hot_bytes: usize,

    pub hot_storages: usize,

    pub rebuildable_bytes: usize,

    pub pinned_bytes: usize,
}

#[derive(Debug, Default)]
pub(super) struct HotWindow {
    samples: VecDeque<usize>,

    peak: usize,
}

impl HotWindow {
    pub(crate) fn push(&mut self, bytes: usize) {
        if self.samples.len() == crate::state::snapshots::HOT_WINDOW_TICKS
            && let Some(dropped) = self.samples.pop_front()
            && dropped == self.peak
        {
            self.peak = self.samples.iter().copied().fold(0, usize::max);
        }
        self.samples.push_back(bytes);
        self.peak = self.peak.max(bytes);
    }

    pub(super) fn peak(&self) -> usize {
        self.peak
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct PixelLeaf {
    pub bytes: usize,

    pub read_at: u64,

    pub rebuildable: bool,
}

impl SurfaceRegistry {
    pub fn surface_stats(&self) -> SurfaceStats {
        let mut stats = self.surfaces.borrow().stats();
        let tiers = self.cpu_pixel_tiers();
        stats.cpu_pixels_bytes = tiers.bytes;
        stats.cpu_pixel_storages = tiers.storages;
        stats.cpu_hot_bytes = tiers.hot_bytes;
        stats.cpu_hot_storages = tiers.hot_storages;
        stats.cpu_rebuildable_bytes = tiers.rebuildable_bytes;
        stats.cpu_pinned_bytes = tiers.pinned_bytes;
        stats.cpu_pixel_evictions = self.cpu_pixel_evictions;
        stats.cpu_pixel_reload_gaps = crate::surface::composite::pixel_reload_gaps();
        stats.cpu_pixel_reloads = stats.cpu_pixel_reload_gaps.iter().sum();
        stats.composite_execute_ns = crate::surface::composite::composite_execute_ns();
        stats.frozen_pixels = self.frozen_pixels.len();
        (stats.gpu_snapshot_bytes, stats.gpu_snapshot_versions) = self.gpu_snapshot_ledger();
        stats
    }
    pub(crate) fn note_kernel(&mut self, kind: SurfaceCommandKind, started: std::time::Instant) {
        self.surfaces.borrow_mut().note_kernel(kind, started.elapsed());
    }
    pub fn surface_authority(&self, layer: &LayerId) -> SurfaceAuthority {
        self.surfaces.borrow().authority(layer)
    }
    pub fn surface_table(&self) -> Vec<SurfaceEntry> {
        let mut entries: Vec<SurfaceEntry> = self.surfaces.borrow().entries().collect();
        entries.sort_by(|a, b| a.layer.cmp(&b.layer));
        entries
    }
    pub fn surface_version(&self, layer: &LayerId) -> Option<Rc<SurfaceVersion>> {
        self.surfaces.borrow().current(layer)
    }
    pub fn surface_commands(&self) -> Vec<SurfaceCommand> {
        self.surfaces.borrow().commands().to_vec()
    }
    pub fn set_surface_sink(&mut self, sink: Box<dyn SurfaceSink>) {
        self.surfaces.borrow_mut().set_sink(sink);
    }
    pub(crate) fn resident_version(&self, layer: &LayerId) -> Option<Rc<SurfaceVersion>> {
        self.surfaces.borrow().current(layer)
    }
    pub(crate) fn surface_sink_supports(&self, op: &SurfaceOp) -> bool {
        self.surfaces.borrow().supports(op)
    }
    pub(crate) fn execute_surface(&mut self, command: &SurfaceCommand, inputs: &[SurfaceInput]) -> SurfaceOutcome {
        let outcome = self.surfaces.borrow_mut().execute(command, inputs);
        self.surface_edit_on_gpu.set(matches!(outcome, SurfaceOutcome::Gpu(_)));
        outcome
    }
    pub fn set_gpu_snapshot_budget(&mut self, bytes: usize) {
        self.gpu_snapshot_budget = bytes;
    }

    pub fn set_cpu_pixel_budget(&mut self, bytes: usize) {
        self.cpu_pinned_budget = Some(bytes);
    }

    pub fn set_cpu_pixel_budget_cap(&mut self, bytes: usize) {
        self.cpu_pixel_cap = bytes;
    }

    pub fn set_cpu_pixel_warm_ticks(&mut self, ticks: u64) {
        self.cpu_warm_ticks = ticks.max(1);
        set_pixel_warm_ticks(self.cpu_warm_ticks);
    }

    pub fn cpu_pixel_warm_ticks(&self) -> u64 {
        self.cpu_warm_ticks
    }

    pub fn cpu_pixel_budget(&self) -> usize {
        self.cpu_pinned_budget.unwrap_or_else(|| {
            let derived = self.hot_window.peak().saturating_mul(3) / 2;
            derived
                .max(crate::state::snapshots::CPU_PIXEL_BUDGET_FLOOR_BYTES)
                .min(self.cpu_pixel_cap)
        })
    }

    pub fn cpu_pixel_hot_peak(&self) -> usize {
        self.hot_window.peak()
    }

    pub(crate) fn cpu_pixel_budget_is_capped(&self, hot_bytes: usize) -> bool {
        self.cpu_pinned_budget.is_some() || hot_bytes.saturating_mul(3) / 2 >= self.cpu_pixel_cap
    }

    pub(crate) fn note_hot_tick(&mut self, hot_bytes: usize) {
        self.hot_window.push(hot_bytes);
    }

    pub fn install_version(
        &mut self,
        layer: &LayerId,
        seq: u64,
        source: crate::surface::version::SurfaceSource,
        content: Rc<FrozenSurface>,
    ) -> Rc<crate::surface::version::SurfaceVersion> {
        self.surfaces.borrow_mut().install(layer, seq, source, content)
    }

    pub fn cpu_pixel_ledger(&self) -> (usize, usize) {
        let keys: Vec<usize> =
            crate::pixel_textures_held_as("/yu-gfx/src/", &[HoldKind::Snapshot, HoldKind::LiveSurface]).collect();
        let bytes = REGISTRY.with(|registry| registry.borrow().bytes(&keys));
        (bytes, keys.len())
    }

    pub fn cpu_pixel_tiers(&self) -> PixelTiers {
        self.cpu_pixel_leaves()
            .into_values()
            .fold(PixelTiers::default(), |mut tiers, leaf| {
                tiers.bytes = tiers.bytes.saturating_add(leaf.bytes);
                tiers.storages += 1;
                if crate::surface::composite::pixel_leaf_is_hot(leaf.read_at) {
                    tiers.hot_bytes = tiers.hot_bytes.saturating_add(leaf.bytes);
                    tiers.hot_storages += 1;
                }
                if leaf.rebuildable {
                    tiers.rebuildable_bytes = tiers.rebuildable_bytes.saturating_add(leaf.bytes);
                } else {
                    tiers.pinned_bytes = tiers.pinned_bytes.saturating_add(leaf.bytes);
                }
                tiers
            })
    }

    pub fn cpu_pixel_leaves(&self) -> BTreeMap<usize, PixelLeaf> {
        let mut leaves: BTreeMap<usize, PixelLeaf> = BTreeMap::new();
        let mut visit = |leaf: usize, bytes: usize, read_at: u64, rebuildable: bool| {
            leaves
                .entry(leaf)
                .and_modify(|known: &mut PixelLeaf| {
                    known.read_at = known.read_at.max(read_at);
                    known.rebuildable &= rebuildable;
                })
                .or_insert(PixelLeaf {
                    bytes,
                    read_at,
                    rebuildable,
                });
        };
        for entry in self.surfaces.borrow().entries() {
            let Some(version) = &entry.version else {
                continue;
            };
            version.visit_cpu_leaves(&mut visit);
        }
        for version in self.frozen_pixels.values() {
            version.surface.visit_cpu_leaves(&mut visit);
        }
        leaves
    }

    pub fn gpu_snapshot_budget(&self) -> usize {
        self.gpu_snapshot_budget
    }
    pub fn gpu_snapshot_ledger(&self) -> (usize, usize) {
        let mut leaves = BTreeMap::new();
        for entry in self.surfaces.borrow().entries() {
            let Some(version) = &entry.version else {
                continue;
            };
            version.content.visit_gpu_leaves(&mut |leaf, bytes| {
                leaves.insert(leaf, bytes);
            });
        }
        for version in self.frozen_pixels.values() {
            version.surface.visit_gpu_leaves(&mut |leaf, bytes| {
                leaves.insert(leaf, bytes);
            });
        }
        (leaves.values().sum(), leaves.len())
    }
    pub(crate) fn defer_copy(&mut self, kind: CopyKind, source: &LayerId, dest: &LayerId, offsets: CopyOffsetPair) {
        self.deferred_ops.push(DeferredOp::Copy(Box::new(DeferredCopy {
            kind,
            source: source.clone(),
            dest: dest.clone(),
            offsets,
        })));
    }
    pub fn pending_op_count(&self) -> usize {
        self.deferred_ops.len()
    }
    pub(crate) fn has_deferred_ops(&self, id: &LayerId) -> bool {
        self.deferred_ops.iter().any(|op| match op {
            DeferredOp::Image(image) => &image.source == id || image.target.as_ref() == Some(id),
            DeferredOp::Copy(copy) => &copy.source == id || &copy.dest == id,
        })
    }
    pub fn frozen_surface(&self, id: CopyId) -> Option<&crate::FrozenSurface> {
        self.frozen_pixels.get(&id).map(|version| &version.surface)
    }
    pub fn next_copy(&mut self) -> u64 {
        let c = self.copy_seq;
        self.copy_seq += 1;
        c
    }
}
