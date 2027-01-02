mod audit;
mod budgets;
mod memory;
mod residency;
use std::cell::RefCell;
use std::collections::HashMap;
use std::rc::Rc;

pub use budgets::GpuBudgets;
pub use memory::CacheCounts;
pub use memory::CpuMemory;
pub use memory::GpuMemory;
pub use residency::ResidencyStats;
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

const VERTEX_BUDGET_BYTES: usize = 16 * 1024 * 1024;

impl WgpuRenderer {
    #[must_use]
    pub fn screen_target(&self) -> Option<(u64, u32, u32, &wgpu::Texture)> {
        let target = self.gpu.targets.screen()?;
        Some((target.id, target.width, target.height, &target.texture))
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

        let snaps: Vec<(u64, crate::wgpu::surfaces::GpuPixels)> = self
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
        state.borrow_mut().surfaces.set_surface_sink(Box::new(sink));
        Ok(())
    }

    pub fn surface_sink_stats(&self) -> Option<SurfaceSinkStats> {
        self.surface_sink.as_ref().map(|shared| SinkShared::stats(shared))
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
        let store = state.surfaces.surface_stats();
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
        let by_identity: HashMap<usize, surfaces::GpuPixels> = produced.into_iter().collect();
        for surface in frame.frozen_pixels.values() {
            if let yu_gfx::FrozenSurface::Asset(asset) = surface
                && let Some(texture) = by_identity.get(&asset.storage_identity())
            {
                self.gpu.gpu_textures.insert_frozen_gpu(asset, texture);
            }
        }
    }
}

impl GpuBudgets {
    // Each row's evidence (host peaks in l0-final-host, peaks under this table in l0-final-horizon, both
    // under target/macos-soak-evidence) is recorded in docs/GPU.md "GPU budgets".
    pub const HORIZON: GpuBudgets = GpuBudgets {
        targets: 64 * 1024 * 1024,

        renderer_surfaces: 64 * 1024 * 1024,

        sink_surfaces: 96 * 1024 * 1024,

        texture_store: 32 * 1024 * 1024,

        sink_inputs: 32 * 1024 * 1024,

        text_layers: 32 * 1024 * 1024,

        glyph_atlas: 32 * 1024 * 1024,

        idle_textures: 0,
    };
}
