use std::collections::BTreeSet;
use std::rc::Rc;

use crate::FrozenSurface;
use crate::state::GfxState;

#[cfg(target_os = "horizon")]
pub(crate) const DEFAULT_SNAPSHOT_BUDGET_BYTES: usize = 16 * 1024 * 1024;

#[cfg(not(target_os = "horizon"))]
pub(crate) const DEFAULT_SNAPSHOT_BUDGET_BYTES: usize = 64 * 1024 * 1024;

const EVICTIONS_PER_TICK: usize = 8;

impl GfxState {
    pub(crate) fn enforce_snapshot_gpu_budget(&mut self) {
        let (mut bytes, _) = self.surfaces.gpu_snapshot_ledger();
        if bytes <= self.surfaces.gpu_snapshot_budget {
            return;
        }
        let mut seen = BTreeSet::new();
        let mut candidates: Vec<(u64, usize, Rc<FrozenSurface>)> = Vec::new();
        for entry in self.surfaces.surfaces.borrow().entries() {
            let Some(version) = &entry.version else {
                continue;
            };
            let resident = version.content.gpu_resident_bytes();
            if resident == 0 || !seen.insert(version.content.storage_identity()) {
                continue;
            }
            candidates.push((entry.stamp, resident, Rc::clone(&version.content)));
        }
        for version in self.surfaces.frozen_pixels.values() {
            let resident = version.surface.gpu_resident_bytes();
            if resident == 0 || !seen.insert(version.surface.storage_identity()) {
                continue;
            }
            candidates.push((0, resident, Rc::new(version.surface.clone())));
        }
        candidates.sort_by_key(|(stamp, _, _)| *stamp);
        for (_, (_, resident, surface)) in candidates.into_iter().enumerate().take(EVICTIONS_PER_TICK) {
            if bytes <= self.surfaces.gpu_snapshot_budget {
                break;
            }
            if surface.read_pixels().is_ok() {
                surface.release_gpu();
                bytes = bytes.saturating_sub(resident);
            }
        }
        self.drain_readback_failure("SNAPSHOT-BUDGET");
    }
}
