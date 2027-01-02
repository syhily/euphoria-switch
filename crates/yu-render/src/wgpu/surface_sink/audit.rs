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

    pub(crate) fn live_texture_ids(&self, out: &mut std::collections::BTreeSet<u64>) {
        self.visit_textures(&mut |id, _| {
            out.insert(id);
        });
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        self.surfaces.visit_textures(visit);
        self.gpu.visit_textures(visit);
        self.targets.visit_textures(visit);
        self.text_gpu.borrow().visit_textures(visit);
        if let Some(exact) = &self.exact {
            exact.visit_textures(visit);
        }
    }

    pub(crate) fn idle_pool(&self) -> (usize, usize) {
        self.gpu.idle_pool()
    }

    pub(crate) fn holds_texture(&self, id: u64) -> Vec<&'static str> {
        let mut holders = self
            .surfaces
            .holds_texture(id)
            .into_iter()
            .map(|holder| match holder {
                "surfaces.layers" => "sink.surfaces.layers",
                "surfaces.checked_out" => "sink.surfaces.checked_out",
                "surfaces.pending" => "sink.surfaces.pending",
                _ => "sink.surfaces.pool",
            })
            .collect::<Vec<_>>();
        if !self.gpu.holds_texture(id).is_empty() {
            holders.push("sink.textures");
        }
        if self.uploads.values().any(|input| input.id == id) {
            holders.push("sink.uploads");
        }
        if self.fill_inputs.values().any(|input| input.id == id) {
            holders.push("sink.fill_inputs");
        }
        if self.produced.iter().any(|produced| produced.texture.id == id) {
            holders.push("sink.produced");
        }
        if self.holds_text_texture(id) {
            holders.push("sink.text_batches");
        }
        holders
    }

    pub(crate) fn take_outbound(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.outbound)
    }

    pub(crate) fn audit_groups(&self) -> Vec<(u64, &'static str)> {
        let mut live = std::collections::BTreeSet::new();
        self.surfaces.live_texture_ids(&mut live);
        self.gpu.live_texture_ids(&mut live);
        self.text_gpu.borrow().live_texture_ids(&mut live);
        self.targets.live_texture_ids(&mut live);
        let mut pinned = self
            .pipelines
            .audit_groups(&live)
            .into_iter()
            .map(|(id, _)| (id, "sink.bind_groups"))
            .collect::<Vec<_>>();
        if let Some(exact) = &self.exact {
            pinned.extend(
                exact
                    .audit_groups(&live)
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
        stats.pooled_bytes = surfaces.pooled_bytes;
        stats
    }

    pub(crate) fn pinned_groups(&self) -> usize {
        self.audit_groups().len()
    }
}
