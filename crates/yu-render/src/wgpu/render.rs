mod access;
pub(super) mod encode;

use std::rc::Rc;
use std::sync::Arc;

pub use access::CacheCounts;
pub use access::CpuMemory;
pub use access::GpuBudgets;
pub use access::GpuMemory;
use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::Viewport;

use crate::wgpu::GpuStats;
use crate::wgpu::ScaleFilter;
use crate::wgpu::StreamingFrameOutput;
use crate::wgpu::Surface;
use crate::wgpu::WgpuRenderOutput;
use crate::wgpu::WgpuRenderer;
use crate::wgpu::device;
use crate::wgpu::frame;
use crate::wgpu::surface_sink;
use crate::wgpu::surfaces;
use crate::wgpu::textures::Vertex;

type StreamOutput = Result<(WgpuRenderOutput, Option<(u64, u32, u32)>), Diag>;

impl WgpuRenderer {
    pub fn render_frame(&mut self, frame: &CompositorFrame) -> Result<WgpuRenderOutput, Diag> {
        self.render_inner(frame, None, false).map(|(out, _)| out)
    }

    pub fn render_frame_streaming(&mut self, frame: &CompositorFrame) -> Result<StreamingFrameOutput, Diag> {
        let (out, screen) = self.render_inner(frame, None, true)?;
        let Some(screen) = screen else {
            return Err(Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                .with_detail("a streaming frame has no screen target"));
        };
        Ok(StreamingFrameOutput {
            surface: out.surface,
            report: out.report,
            stats: out.stats,
            screen_id: screen.0,
            screen_width: screen.1,
            screen_height: screen.2,
        })
    }

    pub(crate) fn render_inner(
        &mut self,
        frame: &CompositorFrame,
        scale: Option<(Viewport, ScaleFilter)>,
        streaming: bool,
    ) -> StreamOutput {
        let started = std::time::Instant::now();

        self.textures.begin_frame_for(frame);

        let evicted = self.textures.take_evicted_keys();
        if !evicted.is_empty() {
            let released = self.gpu.gpu_textures.release_evicted(&evicted, &mut self.gpu.pipelines);
            log::debug!(
                target: "yu-render",
                "[asset] gpu textures released={released} (cache evicted={})",
                evicted.len()
            );
        }
        self.frame_copy_bytes = 0;
        self.frame_copy_count = 0;
        let snapshots_before = self.gpu.targets.snapshot_count();
        let uploads_before = self.gpu.gpu_textures.total_uploads;
        let bytes_before = self.gpu.gpu_textures.total_upload_bytes;
        let asset_before = self.gpu.gpu_textures.asset_upload_bytes;
        let asset_us_before = self.gpu.gpu_textures.asset_upload_us;

        self.adopt_surface_textures(frame);
        let mut sink = self.sink_handover();
        if !streaming && let Some(buffer) = sink.as_mut().and_then(surface_sink::SinkHandover::take) {
            self.gpu.ctx.queue.submit(Some(buffer));
            Self::complete_sink(&sink);
        }
        let mut prepared = Vec::new();
        let frozen = frame::prepare_frozen(&mut self.gpu, frame, self.tuning.exact_compute, &mut prepared)?;
        if !prepared.is_empty() {
            if !frozen.vertices.is_empty() {
                self.upload_vertices(bytemuck::cast_slice(&frozen.vertices))?;
            }
            let mut encoder = self
                .gpu
                .ctx
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu frozen surfaces"),
                });
            self.encode_passes(&frozen, &mut encoder)?;
            self.submit_frame(&mut sink, encoder);
            for (id, tex) in prepared {
                self.gpu.gpu_textures.bump(tex.id);
                self.gpu.targets.set_snapshot(id, tex);
            }
        }
        let mut pending_screen = None;
        let (plan, report, mut phases) = {
            let mut text = self.text.borrow_mut();
            let mut text_gpu = self.text_gpu.borrow_mut();
            frame::plan(frame::PlanInput {
                gpu: &mut self.gpu,
                frame,
                textures: &mut self.textures,
                text_uploads: &mut self.text_uploads,
                source_text_uploads: &mut self.source_text_uploads,
                text: &mut text,
                text_gpu: Some(&mut text_gpu),
                tuning: self.tuning,
                scratch: &mut self.plan_scratch,
                screen_content: frame::ScreenContentInput {
                    previous: self.screen_content.as_ref(),
                    pending: &mut pending_screen,
                    reuse: self.tuning.screen_prefix_reuse,
                },
            })?
        };
        if (!self.warm_uploads.is_empty() || self.warm_requests.len() > 0)
            && Self::warm_time_allowed(self.tuning.warm_upload_budget_us, started.elapsed())
        {
            self.warm_one_texture();
        }
        let t_plan = started.elapsed();

        let vertex_bytes = bytemuck::cast_slice::<Vertex, u8>(&plan.vertices);
        if !plan.vertices.is_empty() {
            self.upload_vertices(vertex_bytes)?;
        }
        let mut encoder = self
            .gpu
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu frame"),
            });
        let encoded_draws = self.encode_passes(&plan, &mut encoder)?;
        let draw_calls = encoded_draws + u64::from(scale.is_some());
        self.total_draw_calls += draw_calls;

        let t_encode = started.elapsed() - t_plan;

        let surface_released = self.gpu.surfaces.stats().released;
        if !evicted.is_empty() || surface_released != self.last_surface_released || frame.frame % 60 == 0 {
            self.last_surface_released = surface_released;
            self.live_tex_scratch.clear();
            self.gpu.surfaces.live_texture_ids(&mut self.live_tex_scratch);
            self.gpu.targets.live_texture_ids(&mut self.live_tex_scratch);
            self.gpu.gpu_textures.live_texture_ids(&mut self.live_tex_scratch);
            self.source_text_uploads.live_texture_ids(&mut self.live_tex_scratch);
            self.text_uploads.live_texture_ids(&mut self.live_tex_scratch);
            self.text_gpu.borrow().live_texture_ids(&mut self.live_tex_scratch);
            if let Some(shared) = &self.surface_sink {
                shared.borrow().live_texture_ids(&mut self.live_tex_scratch);
            }
            self.gpu.gpu_textures.retain_versions(&self.live_tex_scratch);
            #[cfg(debug_assertions)]
            self.audit_live_groups();
        }

        let screen_width = frame.viewport.width;
        let screen_height = frame.viewport.height;
        let needs_cpu_screen = !streaming;

        let t_read0 = started.elapsed();
        let (screen_surface, screen_readback_bytes) = if !needs_cpu_screen {
            self.gpu.ctx.queue.submit(Some(encoder.finish()));
            let reused = match &self.backbuffer {
                Some(prev) => Arc::clone(prev),
                None => Arc::new(Surface::new(screen_width, screen_height, [0, 0, 0, 255])),
            };
            (reused, 0u64)
        } else {
            let screen = self.gpu.targets.screen().ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail("no screen target at frame end")
            })?;
            let (prefix, chained) = Self::take_sink_prefix(&mut sink);
            let out = if streaming {
                self.readback.read_shared(
                    &self.gpu.ctx,
                    &screen.texture,
                    screen_width,
                    screen_height,
                    encoder,
                    prefix,
                )?
            } else {
                self.readback.read_now_shared(
                    &self.gpu.ctx,
                    &screen.texture,
                    screen_width,
                    screen_height,
                    encoder,
                    prefix,
                )?
            };
            if chained {
                Self::complete_sink(&sink);
            }
            let bytes = out.rgba.len() as u64;
            (ensure_opaque_surface_alpha(out), bytes)
        };
        self.gpu.surfaces.after_submit(&self.gpu.ctx.queue);
        if let Some(shared) = &self.surface_sink {
            shared.borrow_mut().settle_frame();
        }
        let mut retired = self.gpu.surfaces.take_retired();
        retired.extend(self.gpu.gpu_textures.take_retired());
        retired.extend(self.gpu.targets.take_retired());
        if let Some(shared) = &self.surface_sink {
            retired.extend(shared.borrow_mut().take_outbound());
        }
        self.forget_retired(&retired);
        drop(sink);

        *self.screen_surface.borrow_mut() = self.gpu.targets.screen().map(surfaces::TexRef::from_target);
        let t_readback = started.elapsed() - t_read0;
        phases.timing.plan_us = t_plan.as_micros() as u64;
        phases.timing.encode_us = t_encode.as_micros() as u64;
        if needs_cpu_screen {
            phases.timing.readback_us = t_readback.as_micros() as u64;
        } else {
            phases.timing.submit_us = t_readback.as_micros() as u64;
        }
        phases.timing.asset_upload_us = self.gpu.gpu_textures.asset_upload_us.saturating_sub(asset_us_before);
        self.record_surface_phases(&mut phases);
        phases.draw_calls = draw_calls;
        phases.transfer.copy_bytes = self.frame_copy_bytes;
        phases.copy_count = self.frame_copy_count;
        phases.snapshot_alloc = self.gpu.targets.snapshot_count().saturating_sub(snapshots_before) as u64;
        phases.transfer.uploads = self.gpu.gpu_textures.total_uploads - uploads_before;
        phases.transfer.upload_bytes = self.gpu.gpu_textures.total_upload_bytes - bytes_before;
        phases.transfer.upload_asset_bytes = self.gpu.gpu_textures.asset_upload_bytes.saturating_sub(asset_before);

        let readback_bytes;
        let surface = match scale {
            Some((output, filter)) => {
                let mut encoder = self
                    .gpu
                    .ctx
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("yu-backend-wgpu display scale"),
                    });
                self.encode_scale(filter, output, &mut encoder)?;
                let target = self.gpu.targets.scale().ok_or_else(|| {
                    Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                        .with_detail("missing the display scale target")
                })?;

                let scale_start = started.elapsed();
                let surface = self.scale_readback.read_now_shared(
                    &self.gpu.ctx,
                    &target.texture,
                    output.width,
                    output.height,
                    encoder,
                    None,
                )?;
                phases.timing.readback_us += (started.elapsed() - scale_start).as_micros() as u64;
                readback_bytes = screen_readback_bytes + surface.rgba.len() as u64;
                surface
            }
            None => {
                readback_bytes = screen_readback_bytes;
                Arc::clone(&screen_surface)
            }
        };
        let surface = if scale.is_some() {
            ensure_opaque_surface_alpha(surface)
        } else {
            surface
        };
        let screen_handle = if streaming {
            self.gpu
                .targets
                .screen()
                .map(|target| (target.id, target.width, target.height))
        } else {
            None
        };
        self.backbuffer = Some(screen_surface);
        self.screen_content = pending_screen;
        let total = started.elapsed();
        phases.timing.tail_us = (total.as_micros() as u64).saturating_sub(
            phases.timing.plan_us + phases.timing.encode_us + phases.timing.submit_us + phases.timing.readback_us,
        );
        phases.transfer.readback_bytes = readback_bytes;
        self.last_phases = phases;
        let stats = GpuStats {
            adapter: self.gpu.ctx.adapter_info.clone(),
            draw_calls,
            upload_bytes: self.gpu.gpu_textures.total_upload_bytes - bytes_before,
            total_upload_bytes: self.gpu.gpu_textures.total_upload_bytes,
            pipelines_created: self.gpu.pipelines.total_pipelines_created,
            bind_groups_created: self.gpu.pipelines.total_bind_groups_created,
            pipelines: self.gpu.pipelines.pipelines(),
            bind_groups: self.gpu.pipelines.bind_group_count(),
            cached_textures: self.gpu.gpu_textures.cached_textures(),
            vertex_bytes: vertex_bytes.len() as u64,
            readback_bytes,
        };

        Ok((WgpuRenderOutput { surface, report, stats }, screen_handle))
    }
}

impl WgpuRenderer {
    fn sink_handover(&mut self) -> Option<surface_sink::SinkHandover> {
        let shared = self.surface_sink.as_ref()?;
        let buffer = shared.borrow_mut().take_encoder();
        Some(surface_sink::SinkHandover::new(buffer, Rc::clone(shared)))
    }

    fn take_sink_prefix(sink: &mut Option<surface_sink::SinkHandover>) -> (Option<wgpu::CommandBuffer>, bool) {
        let prefix = sink.as_mut().and_then(surface_sink::SinkHandover::take);
        let chained = prefix.is_some();
        (prefix, chained)
    }

    fn complete_sink(sink: &Option<surface_sink::SinkHandover>) {
        if let Some(sink) = sink {
            sink.complete();
        }
    }

    fn submit_frame(&self, sink: &mut Option<surface_sink::SinkHandover>, encoder: wgpu::CommandEncoder) {
        let (prefix, chained) = Self::take_sink_prefix(sink);
        self.gpu
            .ctx
            .queue
            .submit(prefix.into_iter().chain(std::iter::once(encoder.finish())));
        if chained {
            Self::complete_sink(sink);
        }
    }

    pub(crate) fn settle_surface_sink(&mut self) {
        if let Some(shared) = &self.surface_sink {
            shared.borrow_mut().settle();
        }
    }
}

fn ensure_opaque_surface_alpha(surface: Arc<Surface>) -> Arc<Surface> {
    if opaque_alpha(&surface.rgba) {
        return surface;
    }
    let mut owned = surface;
    let rgba = &mut Arc::make_mut(&mut owned).rgba;
    let full_end = rgba.len() & !7;
    for block in rgba[..full_end].chunks_exact_mut(8) {
        let word = u64::from_ne_bytes(block.try_into().expect("eight-byte block"));
        if word & OPAQUE_ALPHA_MASK != OPAQUE_ALPHA_MASK {
            block.copy_from_slice(&(word | OPAQUE_ALPHA_MASK).to_ne_bytes());
        }
    }
    for px in rgba[full_end..].chunks_exact_mut(4) {
        px[3] = 255;
    }
    owned
}

const OPAQUE_ALPHA_MASK: u64 = 0xff00_0000_ff00_0000;

fn opaque_alpha(rgba: &[u8]) -> bool {
    let full_end = rgba.len() & !15;
    for chunk in rgba[..full_end].chunks_exact(16) {
        let a: [u8; 8] = chunk[..8].try_into().expect("eight-byte half");
        let b: [u8; 8] = chunk[8..].try_into().expect("eight-byte half");
        if (u64::from_ne_bytes(a) & OPAQUE_ALPHA_MASK) != OPAQUE_ALPHA_MASK
            || (u64::from_ne_bytes(b) & OPAQUE_ALPHA_MASK) != OPAQUE_ALPHA_MASK
        {
            return false;
        }
    }
    rgba[full_end..].chunks_exact(4).all(|px| px[3] == 255)
}
