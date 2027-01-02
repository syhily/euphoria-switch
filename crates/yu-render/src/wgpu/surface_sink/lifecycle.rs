use std::cell::RefCell;
use std::rc::Rc;

use yu_diag::Diag;

use crate::wgpu::readback::ReadbackCache;
use crate::wgpu::surface_sink::shared::SinkShared;
use crate::wgpu::surface_sink::shared::VERTEX_IDLE_CAPACITY;
use crate::wgpu::surface_sink::shared::VERTEX_IDLE_FLUSHES;
use crate::wgpu::surface_sink::shared::VertexSlot;
use crate::wgpu::surface_sink::text::vertex_stride;
use crate::wgpu::surfaces::GpuPixels;

pub(crate) struct SinkHandover {
    pub(crate) buffer: Option<wgpu::CommandBuffer>,
    pub(crate) shared: Rc<RefCell<SinkShared>>,
}

impl SinkShared {
    pub(crate) fn submit(&mut self) -> bool {
        let Some(buffer) = self.take_encoder() else {
            return false;
        };
        self.ctx.submit(Some(buffer));
        self.after_external_submit();
        true
    }

    pub(crate) fn take_encoder(&mut self) -> Option<wgpu::CommandBuffer> {
        self.encoder.take().map(|encoder| encoder.finish())
    }

    pub(crate) fn after_external_submit(&mut self) {
        self.surfaces.after_submit(&self.ctx.queue);
        self.retire_groups();
        self.stats.submits = self.stats.submits.saturating_add(1);
        self.release_vertices();
    }

    pub(crate) fn settle(&mut self) {
        self.submit();
    }

    pub(crate) fn settle_frame(&mut self) {
        self.surfaces.after_submit(&self.ctx.queue);
        self.retire_groups();
        self.reset_uniform_ring();
    }

    pub(crate) fn reset_uniform_ring(&mut self) {
        if self.encoder.is_none()
            && let Some(exact) = &self.exact
        {
            exact.begin_frame();
        }
    }

    pub(crate) fn submit_buffer(&mut self, buffer: wgpu::CommandBuffer) {
        self.ctx.submit(Some(buffer));
        self.after_external_submit();
    }

    pub(crate) fn release_vertices(&mut self) {
        if let Some(slot) = self.vertices.as_mut() {
            if slot.cursor == 0 {
                self.vertex_idle = self.vertex_idle.saturating_add(1);
            } else {
                self.vertex_idle = 0;
            }
            slot.cursor = 0;
        }
        if self.vertex_idle >= VERTEX_IDLE_FLUSHES
            && self
                .vertices
                .as_ref()
                .is_some_and(|slot| slot.capacity > VERTEX_IDLE_CAPACITY)
        {
            self.vertices = None;
        }
    }

    pub(crate) fn acquire(&mut self, width: u32, height: u32, what: &'static str) -> Result<GpuPixels, Diag> {
        let before = self.surfaces.stats();
        let result = match self.surfaces.acquire(&self.ctx, width, height, what) {
            Ok(texture) => Ok(texture),
            Err(diag) if diag.code.as_ref() == "gpu.surface.budget" => {
                self.submit();
                self.surfaces.recycle_completed();
                let retry = self.surfaces.acquire(&self.ctx, width, height, what);
                if retry
                    .as_ref()
                    .is_err_and(|diag| diag.code.as_ref() == "gpu.surface.budget")
                {
                    self.stats.budget_refusals = self.stats.budget_refusals.saturating_add(1);
                }
                retry
            }
            Err(diag) => Err(diag),
        };
        let after = self.surfaces.stats();
        self.pool_created += after.created.saturating_sub(before.created);
        self.pool_reused += after.reused.saturating_sub(before.reused);
        result
    }

    pub(crate) fn flush(&mut self) -> bool {
        self.finish_text();
        self.produced
            .retain(|produced| produced.tick == self.tick && produced.source.is_alive());
        let handed_over = self.encoder.is_some();
        self.stats.peak_live_textures = self.surfaces.peak_live();
        self.release_cold_uploads();
        self.release_fill_inputs();
        self.evict_uploads_to_budget();
        self.resident
            .retain(|_, entry| entry.source.is_alive() && entry.texture.strong_count() != 0);
        self.tick = self.tick.wrapping_add(1);
        self.surfaces.begin_frame(self.tick);
        self.retire_groups();
        if handed_over {
            self.stats.flushes = self.stats.flushes.saturating_add(1);
        }
        handed_over
    }

    pub(crate) fn write_vertices(&mut self, bytes: &[u8]) -> Result<(wgpu::Buffer, u32), Diag> {
        let needed = bytes.len() as u64;
        if self
            .vertices
            .as_ref()
            .is_none_or(|slot| slot.cursor + needed > slot.capacity)
        {
            let capacity = needed.next_power_of_two().max(64 * 1024);
            let buffer = self
                .ctx
                .checked_oom(&format!("surface sink vertices {capacity}B"), || {
                    self.ctx.device.create_buffer(&wgpu::BufferDescriptor {
                        label: Some("yu-backend-wgpu surface sink vertices"),
                        size: capacity,
                        usage: wgpu::BufferUsages::VERTEX | wgpu::BufferUsages::COPY_DST,
                        mapped_at_creation: false,
                    })
                })?;
            self.vertices = Some(VertexSlot {
                buffer,
                capacity,
                cursor: 0,
            });
        }
        let slot = self.vertices.as_mut().expect("vertex buffer created above");
        self.ctx.queue.write_buffer(&slot.buffer, slot.cursor, bytes);
        let first_vertex = (slot.cursor / vertex_stride()) as u32;
        slot.cursor += needed;
        Ok((slot.buffer.clone(), first_vertex))
    }

    pub(crate) fn reset(&mut self) {
        self.submit();
        self.gpu.clear_transient(&mut self.pipelines);
        self.targets.clear_snapshots(&mut self.pipelines);
        self.targets.clear_offscreen(&mut self.pipelines);
        self.surfaces.reset();
        self.readback = ReadbackCache::new();
        self.vertices = None;
        self.vertex_idle = 0;
        self.encoder = None;
        self.uploads.clear();
        self.fill_inputs.clear();
        self.input_bytes = 0;
        self.resident.clear();
        self.text_versions.clear();
        self.pipelines.clear_runtime_groups();
        self.produced.clear();
        self.pending = None;
    }

    pub(crate) fn set_surface_budget(&mut self, bytes: Option<usize>) {
        self.surfaces.set_budget(bytes);
    }

    pub(crate) fn surface_budget(&self) -> usize {
        self.surfaces.budget()
    }

    pub(crate) fn input_budget(&self) -> usize {
        self.input_budget
    }

    pub(crate) fn set_input_budget(&mut self, bytes: usize) {
        self.input_budget = bytes;
        self.evict_uploads_to_budget();
        self.readback = ReadbackCache::new();
        self.vertices = None;
        self.vertex_idle = 0;
    }

    pub(crate) fn set_idle_budget(&mut self, bytes: usize) {
        self.gpu.set_idle_budget(bytes);
    }

    pub(crate) fn set_text_composer(&mut self, text: Rc<RefCell<crate::core::TextComposer>>) {
        self.text = text;
    }
}

impl SinkHandover {
    pub(crate) fn new(buffer: Option<wgpu::CommandBuffer>, shared: Rc<RefCell<SinkShared>>) -> Self {
        Self { buffer, shared }
    }

    pub(crate) fn take(&mut self) -> Option<wgpu::CommandBuffer> {
        self.buffer.take()
    }

    pub(crate) fn complete(&self) {
        self.shared.borrow_mut().after_external_submit();
    }
}

impl Drop for SinkHandover {
    fn drop(&mut self) {
        if let Some(buffer) = self.buffer.take() {
            self.shared.borrow_mut().submit_buffer(buffer);
        }
    }
}
