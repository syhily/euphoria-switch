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

// Platform ceilings for the budget derived from the L0 hot set (soak column `l0_resident_bytes`:
// peak 11.9 MiB, live peak 14 MiB over the smoke tier in target/macos-soak-evidence/l0-final-host);
// Horizon's ceiling is the design limit for the 4 GiB console, exercised on Metal by
// `macos-soak --horizon-budgets`.
#[cfg(target_os = "horizon")]
pub(crate) const CPU_PIXEL_BUDGET_CAP_BYTES: usize = 16 * 1024 * 1024;

#[cfg(not(target_os = "horizon"))]
pub(crate) const CPU_PIXEL_BUDGET_CAP_BYTES: usize = 64 * 1024 * 1024;

pub(crate) const CPU_PIXEL_BUDGET_FLOOR_BYTES: usize = 1024 * 1024;

pub(crate) const HOT_WINDOW_TICKS: usize = 600;

impl GfxState {
    pub(crate) fn enforce_cpu_pixel_budget(&mut self) {
        let tiers = self.surfaces.cpu_pixel_tiers();
        let read_this_tick = crate::surface::composite::take_pixel_read_bytes();
        self.surfaces.note_hot_tick(tiers.hot_bytes.max(read_this_tick));
        let budget = self.surfaces.cpu_pixel_budget();
        let cap_bound = self.surfaces.cpu_pixel_budget_is_capped(tiers.hot_bytes);
        if cap_bound && tiers.hot_bytes > budget {
            self.push_diag(
                "PIXEL-BUDGET",
                crate::error::recoverable(
                    "surface.pixels.l0_over_budget",
                    format!(
                        "frozen cpu pixels read this tick ({}) exceed the pixel budget ({}) and the platform cap cannot grow it further",
                        tiers.hot_bytes, budget
                    ),
                ),
            );
        }
        let Some(reload) = self.assets.asset_loader.as_ref().map(std::rc::Rc::clone) else {
            return;
        };
        if tiers.bytes <= budget {
            return;
        }
        let store_held = self.assets.resident_assets.held_addresses();
        let mut evicted = 0usize;
        let ids: Vec<crate::CopyId> = self.surfaces.frozen_pixels.keys().copied().collect();
        for id in ids {
            if evicted >= crate::state::PIXEL_EVICTIONS_PER_TICK {
                break;
            }
            let Some(version) = self.surfaces.frozen_pixels.get(&id) else {
                continue;
            };
            if let Some(surface) = version.surface.evicted(&reload, &store_held) {
                self.surfaces.frozen_pixels.insert(
                    id,
                    FrozenVersion {
                        owner: version.owner.clone(),
                        surface,
                        tinted_glyph: version.tinted_glyph,
                    },
                );
                evicted += 1;
            }
        }
        if evicted < crate::state::PIXEL_EVICTIONS_PER_TICK {
            evicted += self.surfaces.surfaces.borrow_mut().evict_pixels(
                &reload,
                &store_held,
                crate::state::PIXEL_EVICTIONS_PER_TICK - evicted,
            );
        }
        self.surfaces.cpu_pixel_evictions = self.surfaces.cpu_pixel_evictions.saturating_add(evicted as u64);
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
