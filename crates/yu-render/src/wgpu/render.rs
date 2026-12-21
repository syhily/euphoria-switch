mod access;
mod encode;

use std::sync::Arc;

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
use crate::wgpu::frame_needs_cpu_backbuffer;
use crate::wgpu::plan;
use crate::wgpu::plan::FrozenPrepareCaches;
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
        let timing = self.tuning.render_timing;
        let started = std::time::Instant::now();

        self.textures.begin_frame_for(frame);

        let evicted = self.textures.take_evicted_keys();
        if !evicted.is_empty() {
            let released = self.gpu_textures.release_evicted(&evicted, &mut self.pipelines);
            log::debug!(
                target: "yu-render",
                "[asset] gpu textures released={released} (cache evicted={})",
                evicted.len()
            );
        }
        self.frame_copy_bytes = 0;
        self.frame_copy_count = 0;
        let snapshots_before = self.targets.resource_counts().2;
        let uploads_before = self.gpu_textures.total_uploads;
        let bytes_before = self.gpu_textures.total_upload_bytes;
        let asset_before = self.gpu_textures.asset_upload_bytes;
        let asset_us_before = self.gpu_textures.asset_upload_us;

        let reads = plan::plan_reads(frame, &self.targets);
        let mut prepared = Vec::new();
        let frozen = plan::prepare_frozen(
            &self.ctx,
            frame,
            &reads,
            FrozenPrepareCaches {
                gpu: &mut self.gpu_textures,
                pipelines: &mut self.pipelines,
                targets: &mut self.targets,
                surfaces: &mut self.surfaces,
            },
            &mut prepared,
        )?;
        if !prepared.is_empty() {
            if !frozen.vertices.is_empty() {
                self.upload_vertices(bytemuck::cast_slice(&frozen.vertices))?;
            }
            let mut encoder = self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu frozen surfaces"),
            });
            self.encode_passes(&frozen, &mut encoder)?;
            self.ctx.queue.submit(Some(encoder.finish()));
            for (id, tex) in prepared {
                self.targets.set_snapshot(id, tex);
            }
        }
        let (plan, report, mut phases) = plan::plan(plan::PlanInput {
            ctx: &self.ctx,
            frame,
            reads: &reads,
            textures: &mut self.textures,
            gpu: &mut self.gpu_textures,
            pipelines: &mut self.pipelines,
            targets: &mut self.targets,
            surfaces: &mut self.surfaces,
            text_uploads: &mut self.text_uploads,
            source_text_uploads: &mut self.source_text_uploads,
            backbuffer: self.backbuffer.as_deref(),
            backbuffer_gpu: &mut self.backbuffer_gpu,
            screen_surface: self.screen_surface.borrow().as_ref(),
            text: &mut self.text,
            text_gpu: &mut self.text_gpu,
            force_bilinear_scale: self.force_bilinear_scale,
            tuning: self.tuning,
            scratch: &mut self.plan_scratch,
        })?;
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
        let mut encoder = self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("yu-backend-wgpu frame"),
        });
        if let Some(text_gpu) = &self.text_gpu {
            text_gpu.encode(&plan.text_jobs, &mut encoder);
        }
        let encoded_draws = self.encode_passes(&plan, &mut encoder)?;
        let draw_calls = encoded_draws + u64::from(scale.is_some());
        self.total_draw_calls += draw_calls;

        let t_encode = started.elapsed() - t_plan;

        let surface_released = self.surfaces.stats().released;
        if !evicted.is_empty() || surface_released != self.last_surface_released || frame.frame % 60 == 0 {
            self.last_surface_released = surface_released;
            self.live_tex_scratch.clear();
            self.surfaces.live_texture_ids(&mut self.live_tex_scratch);
            self.targets.live_texture_ids(&mut self.live_tex_scratch);
            self.gpu_textures.live_texture_ids(&mut self.live_tex_scratch);
            self.source_text_uploads.live_texture_ids(&mut self.live_tex_scratch);
            self.text_uploads.live_texture_ids(&mut self.live_tex_scratch);
            self.pipelines.retain_textures(&self.live_tex_scratch);
        }

        let screen_width = frame.viewport.width;
        let screen_height = frame.viewport.height;
        let needs_cpu_screen = !streaming || frame_needs_cpu_backbuffer(frame);

        let t_read0 = started.elapsed();
        let (screen_surface, screen_readback_bytes) = if !needs_cpu_screen {
            self.ctx.queue.submit(Some(encoder.finish()));
            let reused = match &self.backbuffer {
                Some(prev) => Arc::clone(prev),
                None => Arc::new(Surface::new(screen_width, screen_height, [0, 0, 0, 255])),
            };
            (reused, 0u64)
        } else {
            let screen = self.targets.screen().ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail("no screen target at frame end")
            })?;
            let out = if streaming {
                self.readback
                    .read_shared(&self.ctx, &screen.texture, screen_width, screen_height, encoder)?
            } else {
                self.readback
                    .read_now_shared(&self.ctx, &screen.texture, screen_width, screen_height, encoder)?
            };

            let bytes = out.rgba.len() as u64;
            (out, bytes)
        };
        self.surfaces.after_submit(&self.ctx.queue);

        *self.screen_surface.borrow_mut() = self.targets.screen().map(surfaces::TexRef::from_target);
        let t_readback = started.elapsed() - t_read0;
        phases.timing.plan_us = t_plan.as_micros() as u64;
        phases.timing.encode_us = t_encode.as_micros() as u64;
        if needs_cpu_screen {
            phases.timing.readback_us = t_readback.as_micros() as u64;
        } else {
            phases.timing.submit_us = t_readback.as_micros() as u64;
        }
        phases.timing.asset_upload_us = self.gpu_textures.asset_upload_us.saturating_sub(asset_us_before);
        phases.draw_calls = draw_calls;
        phases.transfer.copy_bytes = self.frame_copy_bytes;
        phases.copy_count = self.frame_copy_count;
        phases.snapshot_alloc = self.targets.resource_counts().2.saturating_sub(snapshots_before) as u64;
        phases.transfer.uploads = self.gpu_textures.total_uploads - uploads_before;
        phases.transfer.upload_bytes = self.gpu_textures.total_upload_bytes - bytes_before;
        phases.transfer.upload_asset_bytes = self.gpu_textures.asset_upload_bytes.saturating_sub(asset_before);

        let readback_bytes;
        let surface = match scale {
            Some((output, filter)) => {
                let mut encoder = self.ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("yu-backend-wgpu display scale"),
                });
                self.encode_scale(filter, output, &mut encoder)?;
                let target = self.targets.scale().ok_or_else(|| {
                    Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                        .with_detail("missing the display scale target")
                })?;

                let scale_start = started.elapsed();
                let surface = self.scale_readback.read_now_shared(
                    &self.ctx,
                    &target.texture,
                    output.width,
                    output.height,
                    encoder,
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
        let surface = ensure_opaque_surface_alpha(surface);
        let screen_handle = if streaming {
            self.targets
                .screen()
                .map(|target| (target.id, target.width, target.height))
        } else {
            None
        };
        self.backbuffer = Some(screen_surface);
        let total = started.elapsed();
        phases.timing.tail_us = (total.as_micros() as u64).saturating_sub(
            phases.timing.plan_us + phases.timing.encode_us + phases.timing.submit_us + phases.timing.readback_us,
        );
        if timing {
            log::trace!(
                target: "yu-render",
                "[rt] host render_total={:.2}ms plan={:.2} encode={:.2} submit={:.2} readback={:.2} tail={:.2} uploads={} bytes={}",
                total.as_secs_f64() * 1e3,
                t_plan.as_secs_f64() * 1e3,
                t_encode.as_secs_f64() * 1e3,
                phases.timing.submit_us as f64 / 1000.0,
                phases.timing.readback_us as f64 / 1000.0,
                phases.timing.tail_us as f64 / 1000.0,
                phases.transfer.uploads,
                phases.transfer.upload_bytes,
            );
        }
        phases.transfer.readback_bytes = readback_bytes;
        self.last_phases = phases;
        let stats = GpuStats {
            adapter: self.ctx.adapter_info.clone(),
            draw_calls,
            texture_uploads: self.gpu_textures.total_uploads - uploads_before,
            upload_bytes: self.gpu_textures.total_upload_bytes - bytes_before,
            total_texture_uploads: self.gpu_textures.total_uploads,
            total_upload_bytes: self.gpu_textures.total_upload_bytes,
            pipelines_created: self.pipelines.total_pipelines_created,
            bind_groups_created: self.pipelines.total_bind_groups_created,
            pipelines: self.pipelines.pipelines(),
            bind_groups: self.pipelines.bind_group_count(),
            cached_textures: self.gpu_textures.cached_textures(),
            offscreen_targets: self.targets.offscreen_count(),
            layer_composites: self.surfaces.stats().surface_passes as usize,
            vertex_bytes: vertex_bytes.len() as u64,
            readback_bytes,
        };

        Ok((WgpuRenderOutput { surface, report, stats }, screen_handle))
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
