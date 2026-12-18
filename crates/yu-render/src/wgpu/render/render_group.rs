use super::*;

impl WgpuRenderer {
    pub fn render_frame(&mut self, frame: &CompositorFrame) -> Result<WgpuRenderOutput, Diag> {
        self.render_inner(frame, None, false).map(|(out, _)| out)
    }

    pub fn render_frame_scaled(
        &mut self,
        frame: &CompositorFrame,
        output: Viewport,
        filter: ScaleFilter,
    ) -> Result<WgpuRenderOutput, Diag> {
        self.render_inner(frame, Some((output, filter)), false)
            .map(|(out, _)| out)
    }

    pub fn render_frame_streaming(
        &mut self,
        frame: &CompositorFrame,
    ) -> Result<StreamingFrameOutput, Diag> {
        let (out, screen) = self.render_inner(frame, None, true)?;
        let Some(screen) = screen else {
            return Err(
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail("a streaming frame has no screen target"),
            );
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
    ) -> Result<(WgpuRenderOutput, Option<(u64, u32, u32)>), Diag> {
        let timing = self.tuning.render_timing;
        let started = std::time::Instant::now();

        self.textures.begin_frame_for(frame);

        let evicted = self.textures.take_evicted_keys();
        if !evicted.is_empty() {
            let released = self
                .gpu_textures
                .release_evicted(&evicted, &mut self.pipelines);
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
            &mut self.textures,
            &mut self.gpu_textures,
            &mut self.pipelines,
            &mut self.targets,
            &mut self.surfaces,
            &mut prepared,
        )?;
        if !prepared.is_empty() {
            if !frozen.vertices.is_empty() {
                self.upload_vertices(bytemuck::cast_slice(&frozen.vertices))?;
            }
            let mut encoder =
                self.ctx
                    .device
                    .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                        label: Some("yu-backend-wgpu frozen surfaces"),
                    });
            self.encode_passes(&frozen, &mut encoder)?;
            self.ctx.queue.submit(Some(encoder.finish()));
            for (id, tex) in prepared {
                self.targets.set_snapshot(id, tex);
            }
        }
        let (plan, report, mut phases) = plan::plan(
            &self.ctx,
            frame,
            &reads,
            &mut self.textures,
            &mut self.gpu_textures,
            &mut self.pipelines,
            &mut self.targets,
            &mut self.surfaces,
            &mut self.text_uploads,
            &mut self.source_text_uploads,
            self.backbuffer.as_deref(),
            &mut self.backbuffer_gpu,
            self.screen_surface.borrow().as_ref(),
            &mut self.text,
            &mut self.text_gpu,
            self.force_bilinear_scale,
            self.tuning,
        )?;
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
            .ctx
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor {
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
        if !evicted.is_empty()
            || surface_released != self.last_surface_released
            || frame.frame % 60 == 0
        {
            self.last_surface_released = surface_released;
            self.live_tex_scratch.clear();
            self.surfaces.live_texture_ids(&mut self.live_tex_scratch);
            self.targets.live_texture_ids(&mut self.live_tex_scratch);
            self.gpu_textures
                .live_texture_ids(&mut self.live_tex_scratch);
            self.source_text_uploads
                .live_texture_ids(&mut self.live_tex_scratch);
            self.text_uploads
                .live_texture_ids(&mut self.live_tex_scratch);
            self.pipelines.retain_textures(&self.live_tex_scratch);
        }

        let screen_width = frame.viewport.width;
        let screen_height = frame.viewport.height;
        let needs_cpu_screen = !streaming || frame_needs_cpu_backbuffer(frame);

        if self.tuning.readback_debug {
            let group_copies: Vec<String> = frame
                .passes
                .iter()
                .flat_map(|p| p.ops.iter())
                .filter_map(|op| match op {
                    yu_gfx::Op::Copy(c) => Some(c),
                    _ => None,
                })
                .filter(|c| matches!(c.source, yu_gfx::CopySource::Group(_)))
                .map(|c| {
                    format!(
                        "copy{}snap={}",
                        c.id.0,
                        frame.screen_snapshots.contains_key(&c.id)
                    )
                })
                .collect();
            let total_copy = frame
                .passes
                .iter()
                .flat_map(|p| p.ops.iter())
                .filter(|op| matches!(op, yu_gfx::Op::Copy(_)))
                .count();
            log::warn!(
                target: "yu-kernel",
                "[rbwhy] frame={} need={} streaming={} copies={} groupsnap=[{}] snapshots={}",
                frame.frame,
                needs_cpu_screen,
                streaming,
                total_copy,
                group_copies.join(","),
                frame.screen_snapshots.len()
            );
        }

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
            let t_inside = started.elapsed();
            let out = if streaming {
                self.readback.read(
                    &self.ctx,
                    &screen.texture,
                    screen_width,
                    screen_height,
                    encoder,
                )?
            } else {
                self.readback.read_now(
                    &self.ctx,
                    &screen.texture,
                    screen_width,
                    screen_height,
                    encoder,
                )?
            };

            if self.tuning.readback_debug {
                log::warn!(
                    target: "yu-kernel",
                    "[rbtime] frame={} pre={}us read={}us total={}us",
                    frame.frame,
                    (t_inside - t_read0).as_micros(),
                    (started.elapsed() - t_inside).as_micros(),
                    (started.elapsed() - t_read0).as_micros()
                );
            }
            let bytes = out.rgba.len() as u64;
            (Arc::new(out), bytes)
        };
        self.surfaces.after_submit(&self.ctx.queue);

        *self.screen_surface.borrow_mut() =
            self.targets.screen().map(surfaces::TexRef::from_target);
        let t_readback = started.elapsed() - t_read0;
        phases.plan_us = t_plan.as_micros() as u64;
        phases.encode_us = t_encode.as_micros() as u64;
        if needs_cpu_screen {
            phases.readback_us = t_readback.as_micros() as u64;
        } else {
            phases.submit_us = t_readback.as_micros() as u64;
        }
        phases.asset_upload_us = self
            .gpu_textures
            .asset_upload_us
            .saturating_sub(asset_us_before);
        phases.draw_calls = draw_calls;
        phases.copy_bytes = self.frame_copy_bytes;
        phases.copy_count = self.frame_copy_count;
        phases.snapshot_alloc = self
            .targets
            .resource_counts()
            .2
            .saturating_sub(snapshots_before) as u64;
        phases.uploads = self.gpu_textures.total_uploads - uploads_before;
        phases.upload_bytes = self.gpu_textures.total_upload_bytes - bytes_before;
        phases.upload_asset_bytes = self
            .gpu_textures
            .asset_upload_bytes
            .saturating_sub(asset_before);

        let readback_bytes;
        let surface = match scale {
            Some((output, filter)) => {
                let mut encoder =
                    self.ctx
                        .device
                        .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                            label: Some("yu-backend-wgpu display scale"),
                        });
                self.encode_scale(filter, output, &mut encoder)?;
                let target = self.targets.scale().ok_or_else(|| {
                    Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                        .with_detail("missing the display scale target")
                })?;

                let scale_start = started.elapsed();
                let surface = self.scale_readback.read_now(
                    &self.ctx,
                    &target.texture,
                    output.width,
                    output.height,
                    encoder,
                )?;
                phases.readback_us += (started.elapsed() - scale_start).as_micros() as u64;
                readback_bytes = screen_readback_bytes + surface.rgba.len() as u64;
                Arc::new(surface)
            }
            None => {
                readback_bytes = screen_readback_bytes;
                Arc::clone(&screen_surface)
            }
        };
        let screen_handle = if streaming {
            self.targets
                .screen()
                .map(|target| (target.id, target.width, target.height))
        } else {
            None
        };
        self.backbuffer = Some(screen_surface);
        let total = started.elapsed();
        phases.tail_us = (total.as_micros() as u64).saturating_sub(
            phases.plan_us + phases.encode_us + phases.submit_us + phases.readback_us,
        );
        if timing {
            log::trace!(
                target: "yu-render",
                "[rt] host render_total={:.2}ms plan={:.2} encode={:.2} submit={:.2} readback={:.2} tail={:.2} uploads={} bytes={}",
                total.as_secs_f64() * 1e3,
                t_plan.as_secs_f64() * 1e3,
                t_encode.as_secs_f64() * 1e3,
                phases.submit_us as f64 / 1000.0,
                phases.readback_us as f64 / 1000.0,
                phases.tail_us as f64 / 1000.0,
                phases.uploads,
                phases.upload_bytes,
            );
        }
        phases.readback_bytes = readback_bytes;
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
            bind_groups: self.pipelines.bind_groups(),
            cached_textures: self.gpu_textures.cached_textures(),
            offscreen_targets: self.targets.offscreen_count(),
            layer_composites: self.surfaces.stats().surface_passes as usize,
            vertex_bytes: vertex_bytes.len() as u64,
            readback_bytes,
        };

        Ok((
            WgpuRenderOutput {
                surface,
                report,
                stats,
            },
            screen_handle,
        ))
    }
}
