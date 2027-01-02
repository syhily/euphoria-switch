use std::time::Duration;

use crate::surface::command::SurfaceCommandKind;
use crate::surface::command::SurfaceOp;
use crate::surface::command::SurfaceOpClass;
use crate::surface::store::SurfaceAuthority;
use crate::surface::store::SurfaceStore;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum CopySource {
    Root,

    Group,

    Layer,

    Snapshot,

    Missing,
}

impl CopySource {
    pub const ALL: [Self; 5] = [Self::Root, Self::Group, Self::Layer, Self::Snapshot, Self::Missing];

    pub const COUNT: usize = Self::ALL.len();

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::Root => "root",
            Self::Group => "group",
            Self::Layer => "layer",
            Self::Snapshot => "snapshot",
            Self::Missing => "missing",
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(usize)]
pub enum FreezeRefusal {
    NodeMissing,

    HiddenWindow,

    RegionOutOfBounds,

    OverlayNotReady,

    CompositeRejected,

    TransitionUnsupported,

    NestedNonGroup,

    ChildNotExecutable,

    ChildOffsetOverflow,

    MainGroupNested,

    GroupPendingText,

    GroupCanvasEmpty,

    ChildTextUnpaintable,

    ChildNoPixels,
}

impl FreezeRefusal {
    pub const ALL: [Self; 14] = [
        Self::NodeMissing,
        Self::HiddenWindow,
        Self::RegionOutOfBounds,
        Self::OverlayNotReady,
        Self::CompositeRejected,
        Self::TransitionUnsupported,
        Self::NestedNonGroup,
        Self::ChildNotExecutable,
        Self::ChildOffsetOverflow,
        Self::MainGroupNested,
        Self::GroupPendingText,
        Self::GroupCanvasEmpty,
        Self::ChildTextUnpaintable,
        Self::ChildNoPixels,
    ];

    pub const COUNT: usize = Self::ALL.len();

    pub const fn index(self) -> usize {
        self as usize
    }

    pub const fn permanent(self) -> bool {
        matches!(
            self,
            Self::NodeMissing
                | Self::RegionOutOfBounds
                | Self::NestedNonGroup
                | Self::ChildOffsetOverflow
                | Self::MainGroupNested
                | Self::GroupCanvasEmpty
        )
    }

    pub const fn name(self) -> &'static str {
        match self {
            Self::NodeMissing => "node_missing",
            Self::HiddenWindow => "hidden_window",
            Self::RegionOutOfBounds => "region_out_of_bounds",
            Self::OverlayNotReady => "overlay_not_ready",
            Self::CompositeRejected => "composite_rejected",
            Self::TransitionUnsupported => "transition_unsupported",
            Self::NestedNonGroup => "nested_non_group",
            Self::ChildNotExecutable => "child_not_executable",
            Self::ChildOffsetOverflow => "child_offset_overflow",
            Self::MainGroupNested => "main_group_nested",
            Self::GroupPendingText => "group_pending_text",
            Self::GroupCanvasEmpty => "group_canvas_empty",
            Self::ChildTextUnpaintable => "child_text_unpaintable",
            Self::ChildNoPixels => "child_no_pixels",
        }
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct SurfaceStats {
    pub commands: u64,

    pub versions_created: u64,

    pub resident_layers: usize,

    pub installed_bytes: usize,

    pub pinned_bytes: usize,

    pub cow_bytes: u64,

    pub flushes: u64,

    pub apply_us: u64,

    pub retired: u64,

    pub cpu_pixels_bytes: usize,

    pub cpu_pixel_storages: usize,

    pub frozen_pixels: usize,

    pub kind_calls: [u64; SurfaceCommandKind::COUNT],

    pub kind_gpu: [u64; SurfaceCommandKind::COUNT],

    pub kind_us: [u64; SurfaceCommandKind::COUNT],

    pub copy_sources: [u64; CopySource::COUNT],

    pub kernel_ns: u64,

    pub kind_kernel_ns: [u64; SurfaceCommandKind::COUNT],

    pub op_calls: [u64; SurfaceOpClass::COUNT],

    pub op_gpu: [u64; SurfaceOpClass::COUNT],

    pub freeze_refusals: [u64; FreezeRefusal::COUNT],

    pub gpu_snapshot_bytes: usize,

    pub gpu_snapshot_versions: usize,

    pub cpu_hot_bytes: usize,

    pub cpu_hot_storages: usize,

    pub cpu_rebuildable_bytes: usize,

    pub cpu_pinned_bytes: usize,

    pub cpu_pixel_evictions: u64,

    pub cpu_pixel_reloads: u64,

    pub cpu_pixel_reload_gaps: crate::surface::composite::ReloadGaps,

    pub composite_execute_ns: u64,
}

#[derive(Default)]
pub(super) struct StoreCounters {
    versions_created: u64,
    cow_bytes: u64,
    apply_us: u64,
    retired: u64,
    kind_calls: [u64; SurfaceCommandKind::COUNT],
    kind_gpu: [u64; SurfaceCommandKind::COUNT],
    kind_us: [u64; SurfaceCommandKind::COUNT],
    copy_sources: [u64; CopySource::COUNT],
    kernel_ns: u64,
    kind_kernel_ns: [u64; SurfaceCommandKind::COUNT],
    op_calls: [u64; SurfaceOpClass::COUNT],
    op_gpu: [u64; SurfaceOpClass::COUNT],
    freeze_refusals: [u64; FreezeRefusal::COUNT],
}

impl StoreCounters {
    pub(super) fn note_cow(&mut self, bytes: u64) {
        self.cow_bytes = self.cow_bytes.saturating_add(bytes);
    }

    pub(super) fn note_publish(&mut self, op: &SurfaceOp) {
        self.versions_created = self.versions_created.saturating_add(1);
        let kind = op.kind().index();
        self.kind_calls[kind] = self.kind_calls[kind].saturating_add(1);
        let class = op.probe_class().index();
        self.op_calls[class] = self.op_calls[class].saturating_add(1);
    }

    pub(super) fn note_apply(&mut self, op: &SurfaceOp, elapsed: u64, gpu: bool) {
        self.apply_us = self.apply_us.saturating_add(elapsed);
        let kind = op.kind().index();
        self.kind_us[kind] = self.kind_us[kind].saturating_add(elapsed);
        if gpu {
            self.kind_gpu[kind] = self.kind_gpu[kind].saturating_add(1);
            let class = op.probe_class().index();
            self.op_gpu[class] = self.op_gpu[class].saturating_add(1);
        }
    }

    pub(super) fn note_retired(&mut self) {
        self.retired = self.retired.saturating_add(1);
    }

    fn note_kernel(&mut self, kind: SurfaceCommandKind, elapsed: Duration) {
        let ns = u64::try_from(elapsed.as_nanos()).unwrap_or(u64::MAX);
        self.kernel_ns = self.kernel_ns.saturating_add(ns);
        let index = kind.index();
        self.kind_kernel_ns[index] = self.kind_kernel_ns[index].saturating_add(ns);
    }

    fn note_freeze_refusal(&mut self, refusal: FreezeRefusal) {
        let index = refusal.index();
        self.freeze_refusals[index] = self.freeze_refusals[index].saturating_add(1);
    }

    fn note_copy_source(&mut self, source: CopySource) {
        let index = source.index();
        self.copy_sources[index] = self.copy_sources[index].saturating_add(1);
    }

    fn snapshot(&self) -> SurfaceStats {
        SurfaceStats {
            versions_created: self.versions_created,
            cow_bytes: self.cow_bytes,
            apply_us: self.apply_us,
            retired: self.retired,
            kind_calls: self.kind_calls,
            kind_gpu: self.kind_gpu,
            kind_us: self.kind_us,
            copy_sources: self.copy_sources,
            kernel_ns: self.kernel_ns,
            kind_kernel_ns: self.kind_kernel_ns,
            op_calls: self.op_calls,
            op_gpu: self.op_gpu,
            freeze_refusals: self.freeze_refusals,
            ..SurfaceStats::default()
        }
    }
}

impl SurfaceStore {
    pub fn note_kernel(&mut self, kind: SurfaceCommandKind, elapsed: Duration) {
        self.counters.note_kernel(kind, elapsed);
    }

    pub fn note_freeze_refusal(&mut self, refusal: FreezeRefusal) {
        self.counters.note_freeze_refusal(refusal);
    }

    pub fn note_copy_source(&mut self, source: CopySource) {
        self.counters.note_copy_source(source);
    }

    pub fn stats(&self) -> SurfaceStats {
        let mut stats = SurfaceStats {
            commands: self.session.recorded(),
            flushes: self.session.flushes(),
            ..self.counters.snapshot()
        };
        let mut storages = std::collections::BTreeMap::new();
        for slot in self.slots.values() {
            let Some(version) = &slot.current else {
                continue;
            };
            if slot.authority != SurfaceAuthority::Resident {
                continue;
            }
            stats.resident_layers += 1;
            version.visit_cpu_leaves(&mut |leaf, bytes, _, _| {
                storages.insert(leaf, bytes);
            });
            if version.snapshot.is_some() {
                stats.pinned_bytes += version.pixel_bytes();
            }
        }
        stats.cpu_pixels_bytes = storages.values().sum();
        stats.cpu_pixel_storages = storages.len();
        stats.installed_bytes = self.installed_total;
        stats
    }
}
