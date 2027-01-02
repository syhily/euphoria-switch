use std::cell::RefCell;

use crate::wgpu::exact_compose::ExactComposer;
use crate::wgpu::surface_sink::SinkMemory;
use crate::wgpu::surface_sink::SurfaceSinkStats;
use crate::wgpu::surface_sink::shared::SinkShared;

impl SinkShared {
    pub(crate) fn retire_groups(&mut self) {
        let retired = self.surfaces.take_retired();
        self.pipelines.forget_textures(&retired);
        if let Some(exact) = &self.exact {
            exact.forget_textures(&retired);
        }
        self.outbound.extend(retired);
        let pages = self.text_gpu.borrow_mut().take_sink_retired();
        self.pipelines.forget_textures(&pages);
        if let Some(exact) = &self.exact {
            exact.forget_textures(&pages);
        }
    }

    pub(crate) fn idle_pool(&self) -> (usize, usize) {
        self.gpu.idle_pool()
    }

    pub(crate) fn parked_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        self.targets.parked_textures(visit);
        self.text_gpu.borrow().parked_textures(visit);
        if let Some(exact) = &self.exact {
            exact.parked_textures(visit);
        }
    }

    pub(crate) fn take_outbound(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.outbound)
    }

    pub(crate) fn audit_groups(&self, live: &std::collections::BTreeSet<u64>) -> Vec<(u64, &'static str)> {
        let mut pinned = self
            .pipelines
            .audit_groups(live)
            .into_iter()
            .map(|(id, _)| (id, "sink.bind_groups"))
            .collect::<Vec<_>>();
        if let Some(exact) = &self.exact {
            pinned.extend(
                exact
                    .audit_groups(live)
                    .into_iter()
                    .map(|(id, _)| (id, "sink.exact.bind_groups")),
            );
        }
        pinned
    }

    pub(crate) fn memory_bytes(&self) -> SinkMemory {
        SinkMemory {
            surfaces: self.surfaces.resident_bytes(),
            textures: self.gpu.live_bytes(),
            readback: self.readback.capacity() as usize,
            vertices: self.vertices.as_ref().map_or(0, |slot| slot.capacity as usize),
            exact: self.exact.as_ref().map_or(0, ExactComposer::live_bytes),
            targets: self.targets.allocated_bytes(),
            produced: self.produced.iter().map(|produced| produced.texture.bytes()).sum(),
            inputs: self.input_bytes,
        }
    }

    pub fn stats(shared: &RefCell<Self>) -> SurfaceSinkStats {
        let shared = shared.borrow();
        let mut stats = shared.stats;
        stats.retired = shared.surfaces.stats().retirement_completed;
        stats.resident_bytes = shared.surfaces.resident_bytes();
        stats.input_bytes = shared.input_bytes;
        stats.peak_live_textures = shared.surfaces.peak_live();
        stats.pool_created = shared.pool_created;
        stats.pool_reused = shared.pool_reused;
        stats.cpu_fallbacks_by = shared.stats.cpu_fallbacks_by;
        stats.budget_refusals = shared.stats.budget_refusals;
        stats.resample_map_bytes = shared.resample_map_bytes;
        (stats.held_textures, stats.held_bytes) = crate::wgpu::surface_sink::readback::closure_held_textures();
        let surfaces = shared.surfaces.stats();
        stats.checked_out = surfaces.checked_out;
        stats.checked_out_held = surfaces.checked_out_held;
        stats.pooled = surfaces.pooled;
        stats.pooled_bytes = surfaces.pooled_bytes;
        stats
    }
}
