use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;

use crate::wgpu::ReadbackCache;
use crate::wgpu::SinkShared;
use crate::wgpu::Surface;
use crate::wgpu::SurfaceSinkStats;
use crate::wgpu::VertexBufferSlot;
use crate::wgpu::WgpuRenderer;
use crate::wgpu::surface_sink;
use crate::wgpu::surfaces;
use crate::wgpu::textures::TOTAL_TARGET_BUDGET;

impl WgpuRenderer {
    #[must_use]
    pub fn screen_target(&self) -> Option<(u64, u32, u32, &wgpu::Texture)> {
        let target = self.gpu.targets.screen()?;
        Some((target.id, target.width, target.height, &target.texture))
    }

    pub fn set_gpu_budget(&mut self, bytes: usize) {
        TOTAL_TARGET_BUDGET.store(bytes, std::sync::atomic::Ordering::Relaxed);
    }

    pub fn target_bytes(&self) -> (usize, usize) {
        (
            self.gpu.targets.allocated_bytes(),
            self.gpu.targets.total_budget_bytes(),
        )
    }

    pub fn read_snapshot(&mut self, id: CopyId) -> Option<Surface> {
        let (width, height, texture) = {
            let target = self.gpu.targets.snapshot(id)?;
            (target.width, target.height, target.texture.clone())
        };
        let encoder = self
            .gpu
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu read snapshot"),
            });
        let surface = self
            .snapshot_readback
            .read_now(&self.gpu.ctx, &texture, width, height, encoder)
            .ok()?;
        Some(surface)
    }

    pub fn read_screen_now(&mut self) -> Result<Surface, Diag> {
        let texture = self
            .screen_target()
            .map(|(_, width, height, texture)| (width, height, texture.clone()))
            .ok_or_else(|| {
                Diag::fatal("platform.gpu.target", yu_diag::Boundary::Platform).with_detail("no screen target")
            })?;
        let encoder = self
            .gpu
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu screen read"),
            });
        self.readback
            .read_now(&self.gpu.ctx, &texture.2, texture.0, texture.1, encoder)
    }

    pub fn dump_layers(&mut self, filter: &str, mut emit: impl FnMut(&str, &Surface)) -> Result<usize, Diag> {
        let items = self.gpu.surfaces.materialized_layers();
        let mut written = 0usize;
        for (id, tex) in items {
            let name = id.display();
            if !filter.is_empty() && !name.contains(filter) {
                continue;
            }
            let encoder = self
                .gpu
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu dump layer"),
                });
            let surface = self
                .readback
                .read_now(&self.gpu.ctx, &tex.texture, tex.width, tex.height, encoder)?;
            emit(&name, &surface);
            written += 1;
        }

        let snaps: Vec<(u64, Rc<crate::wgpu::surfaces::TexRef>)> = self
            .gpu
            .targets
            .snapshot_refs()
            .into_iter()
            .map(|(id, tex)| (id.0, tex))
            .collect();
        for (copy_id, tex) in snaps {
            let encoder = self
                .gpu
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu dump snapshot"),
                });
            let surface = self
                .readback
                .read_now(&self.gpu.ctx, &tex.texture, tex.width, tex.height, encoder)?;
            emit(&format!("snap{copy_id}"), &surface);
            written += 1;
        }
        Ok(written)
    }

    pub(crate) fn upload_vertices(&mut self, bytes: &[u8]) -> Result<(), Diag> {
        let needed = bytes.len() as u64;
        let recreate = self.vertex_buffer.as_ref().is_none_or(|slot| slot.capacity < needed);
        if recreate {
            let capacity = needed.next_power_of_two().max(64 * 1024);
            let buffer = self.gpu.ctx.checked_oom(&format!("vertex buffer {capacity}B"), || {
                self.gpu.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                    label: Some("yu-backend-wgpu vertices"),
                    size: capacity,
                    usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                    mapped_at_creation: false,
                })
            })?;
            self.vertex_buffer = Some(VertexBufferSlot { buffer, capacity });
        }
        let slot = self.vertex_buffer.as_ref().expect("vertex buffer created above");
        self.gpu.ctx.queue.write_buffer(&slot.buffer, 0, bytes);
        Ok(())
    }
}

const VERTEX_BUDGET_BYTES: usize = 16 * 1024 * 1024;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CacheCounts {
    pub pipelines: usize,

    pub bind_groups: usize,

    pub pipelines_created: u64,

    pub bind_groups_created: u64,

    pub gpu_textures: usize,

    pub snapshots: usize,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct GpuBudgets {
    pub targets: usize,

    pub renderer_surfaces: usize,

    pub sink_surfaces: usize,

    pub texture_store: usize,

    pub sink_inputs: usize,

    pub text_layers: usize,

    pub glyph_atlas: usize,

    pub idle_textures: usize,
}

impl GpuBudgets {
    pub const HORIZON: GpuBudgets = GpuBudgets {
        targets: 64 * 1024 * 1024,

        renderer_surfaces: 64 * 1024 * 1024,

        sink_surfaces: 96 * 1024 * 1024,

        texture_store: 64 * 1024 * 1024,

        sink_inputs: 32 * 1024 * 1024,

        text_layers: 32 * 1024 * 1024,

        glyph_atlas: 32 * 1024 * 1024,

        idle_textures: 8 * 1024 * 1024,
    };

    pub fn total(&self) -> usize {
        self.targets
            + self.renderer_surfaces
            + self.sink_surfaces
            + self.texture_store
            + self.sink_inputs
            + self.text_layers
            + self.glyph_atlas
            + self.idle_textures * 2
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct CpuMemory {
    pub texture_cache: usize,

    pub texture_prefetch: usize,

    pub composed_text: u64,

    pub text_bases: u64,

    pub glyph_sheet_blocks: usize,

    pub host_fonts: usize,

    pub total: usize,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct GpuMemory {
    pub targets: usize,

    pub surfaces: usize,

    pub textures: usize,

    pub sink: usize,

    pub readback: usize,

    pub text: usize,

    pub vertices: usize,

    pub text_uploads: usize,

    pub composer: usize,

    pub uniform_buffers: usize,

    pub unaccounted_groups: usize,

    pub total: usize,
}

impl WgpuRenderer {
    pub fn adopt_text_composer(&mut self, text: Rc<RefCell<crate::core::TextComposer>>) {
        if let Some(shared) = &self.surface_sink {
            shared.borrow_mut().set_text_composer(Rc::clone(&text));
        }
        self.text = text;
    }

    pub fn install_surface_sink(&mut self, state: &Rc<RefCell<yu_gfx::GfxState>>) -> Result<(), Diag> {
        let carry = self.tuning.exact_compute.then_some(if self.tuning.exact_carry_relaxed {
            crate::wgpu::exact_compose::ExactCarry::PerPixel
        } else {
            crate::wgpu::exact_compose::ExactCarry::Emulate
        });
        let sink = surface_sink::WgpuSurfaceSink::new(
            self.gpu.ctx.clone(),
            self.text_shared(),
            self.text_gpu_shared(),
            carry,
        )?;
        sink.shared().borrow_mut().set_surface_budget(self.surface_budget);
        self.surface_sink = Some(sink.shared());
        self.surface_state = Some(Rc::clone(state));
        self.last_surface = None;
        state.borrow_mut().set_surface_sink(Box::new(sink));
        Ok(())
    }

    pub fn surface_sink_stats(&self) -> Option<SurfaceSinkStats> {
        self.surface_sink.as_ref().map(|shared| SinkShared::stats(shared))
    }

    #[must_use]
    pub fn pinned_groups(&self) -> usize {
        let mut live = std::collections::BTreeSet::new();
        self.gpu.surfaces.live_texture_ids(&mut live);
        self.gpu.targets.live_texture_ids(&mut live);
        self.gpu.gpu_textures.live_texture_ids(&mut live);
        self.source_text_uploads.live_texture_ids(&mut live);
        self.text_uploads.live_texture_ids(&mut live);
        self.text_gpu.borrow().live_texture_ids(&mut live);
        if let Some(shared) = &self.surface_sink {
            shared.borrow().live_texture_ids(&mut live);
        }
        let mut offenders = self.gpu.pipelines.audit_groups(&live);
        if let Some(composer) = &self.exact_composer {
            offenders.extend(composer.audit_groups(&live));
        }
        offenders.len()
            + self
                .surface_sink
                .as_ref()
                .map_or(0, |shared| shared.borrow().pinned_groups())
    }

    pub fn audit_bind_groups(&self) -> Vec<(u64, &'static str)> {
        let mut live = std::collections::BTreeSet::new();
        self.gpu.surfaces.live_texture_ids(&mut live);
        self.gpu.targets.live_texture_ids(&mut live);
        self.gpu.gpu_textures.live_texture_ids(&mut live);
        self.source_text_uploads.live_texture_ids(&mut live);
        self.text_uploads.live_texture_ids(&mut live);
        self.text_gpu.borrow().live_texture_ids(&mut live);
        let mut offenders = self.gpu.pipelines.audit_groups(&live);
        if let Some(composer) = &self.exact_composer {
            offenders.extend(composer.audit_groups(&live));
        }
        if let Some(shared) = &self.surface_sink {
            offenders.extend(shared.borrow().audit_groups());
        }
        offenders.sort_unstable();
        offenders.dedup();
        offenders
    }

    pub(crate) fn forget_retired(&mut self, ids: &[u64]) {
        self.gpu.pipelines.forget_textures(ids);
        if let Some(composer) = &self.exact_composer {
            composer.forget_textures(ids);
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn audit_live_groups(&self) {
        let mut offenders = self.gpu.pipelines.audit_groups(&self.live_tex_scratch);
        if let Some(composer) = &self.exact_composer {
            offenders.extend(composer.audit_groups(&self.live_tex_scratch));
        }
        if !offenders.is_empty() {
            log::warn!(
                target: "yu-render",
                "[wgpu] {} bind group(s) still reference retired textures: {offenders:?}",
                offenders.len()
            );
        }
    }

    #[must_use]
    pub fn gpu_memory(&self) -> GpuMemory {
        let sink = self.surface_sink.as_ref().map(|shared| shared.borrow().memory_bytes());
        let targets = self.gpu.targets.allocated_bytes();
        let surfaces = self.gpu.surfaces.resident_bytes();
        let textures = self.gpu.gpu_textures.live_bytes();
        let sink = sink.map_or(0, |memory| {
            memory.surfaces + memory.textures + memory.readback + memory.vertices + memory.exact
        });
        let readback =
            (self.readback.capacity() + self.snapshot_readback.capacity() + self.scale_readback.capacity()) as usize;
        let text = self.text_gpu.borrow().live_bytes();
        let vertices = self.vertex_buffer.as_ref().map_or(0, |slot| slot.capacity as usize);
        let unaccounted_groups = self.pinned_groups();
        let text_uploads = self.text_uploads.live_bytes() + self.source_text_uploads.live_bytes();
        let composer = self.exact_composer.as_ref().map_or(0, |composer| composer.live_bytes());
        let uniform_buffers = self.gpu.pipelines.uniform_bytes();
        let total = targets
            + surfaces
            + textures
            + sink
            + readback
            + text
            + vertices
            + text_uploads
            + composer
            + uniform_buffers;
        GpuMemory {
            targets,
            surfaces,
            textures,
            sink,
            readback,
            text,
            vertices,
            text_uploads,
            composer,
            uniform_buffers,
            unaccounted_groups,
            total,
        }
    }

    #[must_use]
    pub fn cpu_memory(&self) -> CpuMemory {
        let (composed_text, text_bases, glyph_sheet_blocks, host_fonts) = self.text.borrow().cpu_bytes();
        let texture_prefetch = self.textures.prefetch_bytes();
        let total = self.textures.resident_bytes()
            + texture_prefetch
            + composed_text as usize
            + text_bases as usize
            + glyph_sheet_blocks
            + host_fonts;
        CpuMemory {
            texture_cache: self.textures.resident_bytes(),
            texture_prefetch,
            composed_text,
            text_bases,
            glyph_sheet_blocks,
            host_fonts,
            total,
        }
    }

    pub fn texture_registry(&self) -> std::collections::BTreeMap<u64, Vec<&'static str>> {
        let mut live = std::collections::BTreeSet::new();
        self.gpu.surfaces.live_texture_ids(&mut live);
        self.gpu.targets.live_texture_ids(&mut live);
        self.gpu.gpu_textures.live_texture_ids(&mut live);
        self.text_uploads.live_texture_ids(&mut live);
        self.source_text_uploads.live_texture_ids(&mut live);
        self.text_gpu.borrow().live_texture_ids(&mut live);
        if let Some(shared) = &self.surface_sink {
            shared.borrow().live_texture_ids(&mut live);
        }
        live.into_iter().map(|id| (id, self.texture_holders(id))).collect()
    }

    pub fn texture_holders(&self, id: u64) -> Vec<&'static str> {
        let mut holders = self.gpu.surfaces.holds_texture(id);
        if self.gpu.targets.holds_texture(id) {
            holders.push("targets");
        }
        holders.extend(self.gpu.gpu_textures.holds_texture(id));
        if self.text_uploads.holds_texture(id) {
            holders.push("text_uploads");
        }
        if self.source_text_uploads.holds_texture(id) {
            holders.push("source_text_uploads");
        }
        holders.extend(self.text_gpu.borrow().holds_texture(id));
        holders.extend(self.gpu.pipelines.holds_texture(id));
        if let Some(composer) = &self.exact_composer
            && composer
                .audit_groups(&std::collections::BTreeSet::new())
                .iter()
                .any(|(texture, _)| *texture == id)
        {
            holders.push("exact_compose.bind_groups");
        }
        if let Some(shared) = &self.surface_sink {
            holders.extend(shared.borrow().holds_texture(id));
        }
        holders.sort_unstable();
        holders.dedup();
        holders
    }

    #[must_use]
    pub fn cache_counts(&self) -> CacheCounts {
        CacheCounts {
            pipelines: self.gpu.pipelines.pipelines(),
            bind_groups: self.gpu.pipelines.bind_group_count(),
            pipelines_created: self.gpu.pipelines.total_pipelines_created,
            bind_groups_created: self.gpu.pipelines.total_bind_groups_created,
            gpu_textures: self.gpu.gpu_textures.cached_textures(),
            snapshots: self.gpu.targets.snapshot_count(),
        }
    }

    #[must_use]
    pub fn gpu_budgets(&self) -> GpuBudgets {
        let text = self.text_gpu.borrow().budgets();
        GpuBudgets {
            targets: self.gpu.targets.total_budget_bytes(),
            renderer_surfaces: self.gpu.surfaces.budget(),
            sink_surfaces: self
                .surface_sink
                .as_ref()
                .map_or(0, |shared| shared.borrow().surface_budget()),
            texture_store: self.textures.budget_bytes(),
            sink_inputs: self
                .surface_sink
                .as_ref()
                .map_or(0, |shared| shared.borrow().input_budget()),
            text_layers: text.0,
            glyph_atlas: text.1,
            idle_textures: self.gpu.gpu_textures.idle_budget(),
        }
    }

    pub fn set_surface_budget(&mut self, bytes: Option<usize>) {
        self.surface_budget = bytes;
        self.gpu.surfaces.set_budget(bytes);
        if let Some(shared) = &self.surface_sink {
            shared.borrow_mut().set_surface_budget(bytes);
        }
    }

    pub fn set_gpu_budgets(&mut self, budgets: &GpuBudgets) {
        TOTAL_TARGET_BUDGET.store(budgets.targets, std::sync::atomic::Ordering::Relaxed);
        self.surface_budget = Some(budgets.sink_surfaces);
        self.gpu.surfaces.set_budget(Some(budgets.renderer_surfaces));
        self.textures.set_budget_bytes(budgets.texture_store);
        self.text_gpu
            .borrow_mut()
            .set_budgets(budgets.text_layers, budgets.glyph_atlas);
        self.gpu.gpu_textures.set_idle_budget(budgets.idle_textures);
        if let Some(shared) = &self.surface_sink {
            let mut sink = shared.borrow_mut();
            sink.set_surface_budget(Some(budgets.sink_surfaces));
            sink.set_input_budget(budgets.sink_inputs);
        }
        self.readback = ReadbackCache::new();
        self.snapshot_readback = ReadbackCache::new();
        self.scale_readback = ReadbackCache::new();
        self.vertex_buffer = None;
    }

    pub fn gpu_memory_cap(&self) -> usize {
        let budgets = self.gpu_budgets();
        budgets.targets
            + budgets.renderer_surfaces
            + budgets.sink_surfaces
            + budgets.texture_store
            + budgets.idle_textures * 2
            + budgets.sink_inputs
            + budgets.text_layers
            + budgets.glyph_atlas
            + crate::wgpu::surfaces::MAX_SURFACE_BYTES * 4
            + VERTEX_BUDGET_BYTES * 2
    }

    pub(crate) fn record_surface_phases(&mut self, phases: &mut crate::core::RenderPhases) {
        let (Some(shared), Some(state)) = (&self.surface_sink, &self.surface_state) else {
            return;
        };
        let Ok(state) = state.try_borrow() else {
            return;
        };
        let store = state.surface_stats();
        let sink = SinkShared::stats(shared);
        let (store_before, sink_before) = self
            .last_surface
            .take()
            .unwrap_or_else(|| (yu_gfx::SurfaceStats::default(), SurfaceSinkStats::default()));
        phases.surface = crate::core::SurfacePhases {
            command_apply_us: store.apply_us.saturating_sub(store_before.apply_us),
            versions_created: store.versions_created.saturating_sub(store_before.versions_created),
            cow_bytes: store.cow_bytes.saturating_sub(store_before.cow_bytes),
            flush_count: store.flushes.saturating_sub(store_before.flushes),
            encoder_submits: sink.submits.saturating_sub(sink_before.submits),
            readpoint_submits: sink.readpoint_submits.saturating_sub(sink_before.readpoint_submits),
            executed: sink.executed.saturating_sub(sink_before.executed),
            readback_bytes: sink.readback_bytes.saturating_sub(sink_before.readback_bytes),
            readback_us: sink.readback_us.saturating_sub(sink_before.readback_us),
            readback_p50_us: sink.readback_p50_us,
            readback_p95_us: sink.readback_p95_us,
            readback_p99_us: sink.readback_p99_us,
            retired_after_fence: sink.retired.saturating_sub(sink_before.retired),
            resident_bytes: sink.resident_bytes,
            cpu_pixels_bytes: store.cpu_pixels_bytes,
            input_bytes: sink.input_bytes,
        };
        self.last_surface = Some((store, sink));
    }

    pub(crate) fn adopt_surface_textures(&mut self, frame: &CompositorFrame) {
        let Some(shared) = &self.surface_sink else {
            return;
        };
        let produced = shared.borrow_mut().take_produced();
        if produced.is_empty() {
            return;
        }
        let by_identity: HashMap<usize, Rc<surfaces::TexRef>> = produced.into_iter().collect();
        for surface in frame.frozen_pixels.values() {
            if let yu_gfx::FrozenSurface::Asset(asset) = surface
                && let Some(texture) = by_identity.get(&asset.storage_identity())
            {
                self.gpu.gpu_textures.insert_frozen_gpu(asset, texture);
            }
        }
    }
}
