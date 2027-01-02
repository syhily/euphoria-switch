use std::collections::BTreeMap;
use std::rc::Rc;

use crate::CopyId;
use crate::FrozenSurface;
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
use crate::surface::session::SurfaceInput;
use crate::surface::session::SurfaceOutcome;

pub struct SurfaceRegistry {
    pub(super) copy_seq: u64,

    pub frozen_pixels: BTreeMap<CopyId, FrozenVersion>,

    pub(super) gpu_snapshot_budget: usize,

    pub(super) cpu_pixel_budget: usize,

    pub(super) surface_edit_on_gpu: std::cell::Cell<bool>,

    pub(super) surfaces: std::cell::RefCell<crate::surface::SurfaceStore>,

    pub(super) deferred_ops: Vec<crate::state::deferred::DeferredOp>,
}

impl SurfaceRegistry {
    pub fn surface_stats(&self) -> SurfaceStats {
        let mut stats = self.surfaces.borrow().stats();
        let (bytes, storages) = self.cpu_pixel_ledger();
        stats.cpu_pixels_bytes = bytes;
        stats.cpu_pixel_storages = storages;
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
        self.cpu_pixel_budget = bytes;
    }

    pub fn cpu_pixel_budget(&self) -> usize {
        self.cpu_pixel_budget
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

    pub(crate) fn frozen_pixels_bytes(&self) -> usize {
        let mut leaves = BTreeMap::new();
        for version in self.frozen_pixels.values() {
            version.surface.visit_cpu_leaves(&mut |leaf, bytes| {
                leaves.insert(leaf, bytes);
            });
        }
        leaves.values().sum()
    }

    pub fn cpu_pixel_ledger(&self) -> (usize, usize) {
        let mut leaves = BTreeMap::new();
        for entry in self.surfaces.borrow().entries() {
            let Some(version) = &entry.version else {
                continue;
            };
            version.visit_cpu_leaves(&mut |leaf, bytes| {
                leaves.insert(leaf, bytes);
            });
        }
        for version in self.frozen_pixels.values() {
            version.surface.visit_cpu_leaves(&mut |leaf, bytes| {
                leaves.insert(leaf, bytes);
            });
        }
        (leaves.values().sum(), leaves.len())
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
