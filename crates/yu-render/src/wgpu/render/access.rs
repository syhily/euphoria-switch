use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;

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
pub struct GpuMemory {
    pub targets: usize,

    pub surfaces: usize,

    pub textures: usize,

    pub sink: usize,

    pub readback: usize,

    pub text: usize,

    pub vertices: usize,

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
        let sink =
            surface_sink::WgpuSurfaceSink::new(self.gpu.ctx.clone(), self.text_shared(), self.text_gpu_shared())?;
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
    pub fn gpu_memory(&self) -> GpuMemory {
        let sink = self.surface_sink.as_ref().map(|shared| shared.borrow().memory_bytes());
        let targets = self.gpu.targets.allocated_bytes();
        let surfaces = self.gpu.surfaces.resident_bytes();
        let textures = self.gpu.gpu_textures.live_bytes();
        let sink = sink.map_or(0, |memory| {
            memory.surfaces + memory.textures + memory.readback + memory.vertices
        });
        let readback =
            (self.readback.capacity() + self.snapshot_readback.capacity() + self.scale_readback.capacity()) as usize;
        let text = self.text_gpu.borrow().live_bytes();
        let vertices = self.vertex_buffer.as_ref().map_or(0, |slot| slot.capacity as usize);
        GpuMemory {
            targets,
            surfaces,
            textures,
            sink,
            readback,
            text,
            vertices,
            total: targets + surfaces + textures + sink + readback + text + vertices,
        }
    }

    #[must_use]
    pub fn gpu_memory_cap(&self) -> usize {
        self.gpu.targets.total_budget_bytes()
            + self.gpu.surfaces.budget() * 2
            + self.textures.budget_bytes()
            + crate::wgpu::textures::IDLE_TEXTURE_POOL_MAX_BYTES * 2
            + crate::wgpu::surface_sink::SINK_INPUT_BUDGET_BYTES
            + crate::wgpu::text_gpu::TEXT_GPU_BUDGET_BYTES
            + crate::wgpu::text_gpu::ATLAS_BUDGET_BYTES
            + crate::wgpu::surfaces::MAX_SURFACE_BYTES * 4
            + VERTEX_BUDGET_BYTES * 2
    }

    pub fn set_surface_budget(&mut self, bytes: Option<usize>) {
        self.surface_budget = bytes;
        self.gpu.surfaces.set_budget(bytes);
        if let Some(shared) = &self.surface_sink {
            shared.borrow_mut().set_surface_budget(bytes);
        }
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
