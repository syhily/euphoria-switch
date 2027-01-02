use std::collections::BTreeMap;

use crate::layer::CopyId;
use crate::state::FrozenVersion;

pub struct SurfaceRegistry {
    pub(super) copy_seq: u64,

    pub frozen_pixels: BTreeMap<CopyId, FrozenVersion>,

    pub(super) gpu_snapshot_budget: usize,

    pub(super) surface_edit_on_gpu: std::cell::Cell<bool>,

    pub(super) surfaces: std::cell::RefCell<crate::surface::SurfaceStore>,

    pub(super) deferred_ops: Vec<crate::state::deferred::DeferredOp>,
}
