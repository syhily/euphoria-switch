use std::collections::BTreeSet;
use std::rc::Rc;

use crate::FrozenSurface;
use crate::HoldKind;
use crate::state::GfxState;
use crate::state::node::FrozenVersion;

#[cfg(target_os = "horizon")]
pub(crate) const DEFAULT_SNAPSHOT_BUDGET_BYTES: usize = 16 * 1024 * 1024;

#[cfg(not(target_os = "horizon"))]
pub(crate) const DEFAULT_SNAPSHOT_BUDGET_BYTES: usize = 64 * 1024 * 1024;

#[cfg(target_os = "horizon")]
pub(crate) const DEFAULT_CPU_PIXEL_BUDGET_BYTES: usize = 32 * 1024 * 1024;

#[cfg(not(target_os = "horizon"))]
pub(crate) const DEFAULT_CPU_PIXEL_BUDGET_BYTES: usize = 128 * 1024 * 1024;

impl GfxState {
    pub(crate) fn enforce_cpu_pixel_budget(&mut self) {
        let budget = self.surfaces.cpu_pixel_budget;
        let Some(reload) = self.assets.asset_loader.as_ref().map(std::rc::Rc::clone) else {
            return;
        };
        let (mut bytes, _) = self.surfaces.cpu_pixel_ledger();
        if bytes <= budget {
            return;
        }
        let mut evicted = 0usize;
        let ids: Vec<crate::CopyId> = self.surfaces.frozen_pixels.keys().copied().collect();
        for id in ids {
            if bytes <= budget || evicted >= crate::state::PIXEL_EVICTIONS_PER_TICK {
                break;
            }
            let Some(version) = self.surfaces.frozen_pixels.get(&id) else {
                continue;
            };
            if let Some(surface) = version.surface.evicted(&reload) {
                self.surfaces.frozen_pixels.insert(
                    id,
                    FrozenVersion {
                        owner: version.owner.clone(),
                        surface,
                        tinted_glyph: version.tinted_glyph,
                    },
                );
                evicted += 1;
                bytes = self.surfaces.cpu_pixel_ledger().0;
            }
        }
        if bytes > budget && evicted < crate::state::PIXEL_EVICTIONS_PER_TICK {
            self.surfaces
                .surfaces
                .borrow_mut()
                .evict_pixels(&reload, budget.saturating_add(self.surfaces.frozen_pixels_bytes()));
        }
    }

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
        for (_, (_, resident, surface)) in candidates
            .into_iter()
            .enumerate()
            .take(crate::state::PIXEL_EVICTIONS_PER_TICK)
        {
            if bytes <= self.surfaces.gpu_snapshot_budget {
                break;
            }
            if surface.read_pixels(HoldKind::Readback).is_ok() {
                surface.release_gpu();
                bytes = bytes.saturating_sub(resident);
            }
        }
        self.drain_readback_failure("SNAPSHOT-BUDGET");
    }
}
