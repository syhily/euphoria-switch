use super::*;

impl WgpuRenderer {
    pub(crate) fn encode_passes(
        &mut self,
        plan: &passes::FramePlan,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<u64, Diag> {
        let mut draw_calls = 0u64;
        let pipelines = &self.pipelines;
        let targets = &self.targets;
        let gpu = &self.gpu_textures;
        let vertex_buffer = self.vertex_buffer.as_ref().map(|slot| &slot.buffer);
        let resolve_view = |id: u64| -> Option<&wgpu::TextureView> {
            plan.views
                .get(&id)
                .or_else(|| gpu.get(id).map(|texture| &texture.view))
                .or_else(|| targets.view_by_id(id))
        };
        let resolve_texture = |id: u64| -> Option<&wgpu::Texture> {
            plan.textures
                .get(&id)
                .or_else(|| gpu.get(id).map(|texture| &texture.texture))
                .or_else(|| targets.texture_by_id(id))
        };
        for pass in &plan.passes {
            for id in &pass.clear_targets {
                let Some(view) = resolve_view(*id) else {
                    return Err(
                        Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                            .with_detail(format!("clear target {id} missing")),
                    );
                };
                let attachments = [Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                        store: wgpu::StoreOp::Store,
                    },
                })];
                let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    multiview_mask: None,
                    label: Some("yu-backend-wgpu clear"),
                    color_attachments: &attachments,
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
            }

            for (id, color) in &pass.clear_colors {
                let Some(view) = resolve_view(*id) else {
                    return Err(
                        Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                            .with_detail(format!("solid clear target {id} missing")),
                    );
                };
                let attachments = [Some(wgpu::RenderPassColorAttachment {
                    view,
                    depth_slice: None,
                    resolve_target: None,
                    ops: wgpu::Operations {
                        load: wgpu::LoadOp::Clear(wgpu::Color {
                            r: f64::from(color[0]),
                            g: f64::from(color[1]),
                            b: f64::from(color[2]),
                            a: f64::from(color[3]),
                        }),
                        store: wgpu::StoreOp::Store,
                    },
                })];
                let _ = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                    multiview_mask: None,
                    label: Some("yu-backend-wgpu clear color"),
                    color_attachments: &attachments,
                    depth_stencil_attachment: None,
                    timestamp_writes: None,
                    occlusion_query_set: None,
                });
            }
            let Some(planned_target) = pass.target.as_ref() else {
                continue;
            };
            if matches!(planned_target, PlannedTarget::Commands) {
                for blit in &pass.blits {
                    let source = resolve_texture(blit.source_id).ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail(
                            format!(
                                "blit({}) source texture {} missing",
                                blit.label, blit.source_id
                            ),
                        )
                    })?;
                    let dest = resolve_texture(blit.dest_id).ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail(
                            format!(
                                "blit({}) target texture {} missing",
                                blit.label, blit.dest_id
                            ),
                        )
                    })?;
                    encoder.copy_texture_to_texture(
                        wgpu::TexelCopyTextureInfo {
                            texture: source,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: blit.src_origin.0,
                                y: blit.src_origin.1,
                                z: 0,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::TexelCopyTextureInfo {
                            texture: dest,
                            mip_level: 0,
                            origin: wgpu::Origin3d {
                                x: blit.dst_origin.0,
                                y: blit.dst_origin.1,
                                z: 0,
                            },
                            aspect: wgpu::TextureAspect::All,
                        },
                        wgpu::Extent3d {
                            width: blit.width,
                            height: blit.height,
                            depth_or_array_layers: 1,
                        },
                    );
                    self.frame_copy_bytes = self.frame_copy_bytes.saturating_add(
                        u64::from(blit.width)
                            .saturating_mul(u64::from(blit.height))
                            .saturating_mul(8),
                    );
                    self.frame_copy_count += 1;
                }

                for paint in &pass.paints {
                    let Some(view) = resolve_view(paint.target_id) else {
                        return Err(
                            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                                .with_detail(format!("fill target {} missing", paint.target_id)),
                        );
                    };
                    let pipeline = pipelines.paint_pipeline(paint.alpha_only).ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                            .with_detail("fill pipeline missing")
                    })?;
                    let bind = pipelines
                        .paint_bind_group(paint.alpha_only, paint.color)
                        .ok_or_else(|| {
                            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                                .with_detail("fill bind group missing")
                        })?;
                    let attachments = [Some(wgpu::RenderPassColorAttachment {
                        view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Load,
                            store: wgpu::StoreOp::Store,
                        },
                    })];
                    let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        multiview_mask: None,
                        label: Some("yu-backend-wgpu surface paint"),
                        color_attachments: &attachments,
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    if let Some(buffer) = vertex_buffer {
                        render_pass.set_vertex_buffer(0, buffer.slice(..));
                    }
                    render_pass.set_pipeline(pipeline);
                    render_pass.set_bind_group(0, bind, &[]);
                    render_pass.draw(paint.first_vertex..paint.first_vertex + 6, 0..1);
                }
                continue;
            }
            let target_view: &wgpu::TextureView = match planned_target {
                PlannedTarget::Screen => {
                    targets.screen().map(|target| &target.view).ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                            .with_detail("missing the screen target")
                    })?
                }
                PlannedTarget::Offscreen(id) => targets
                    .offscreen(id)
                    .map(|target| &target.view)
                    .ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                            .with_detail(format!("missing offscreen target {}", id.display()))
                    })?,
                PlannedTarget::Surface(id) => resolve_view(*id).ok_or_else(|| {
                    Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                        .with_detail(format!("missing layer surface {id}"))
                })?,
                PlannedTarget::Commands => unreachable!("handled above"),
            };
            let load = if pass.load {
                wgpu::LoadOp::Load
            } else {
                wgpu::LoadOp::Clear(pass.clear)
            };
            let attachments = [Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })];
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                multiview_mask: None,
                label: Some("yu-backend-wgpu pass"),
                color_attachments: &attachments,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if let Some(buffer) = vertex_buffer {
                if !pass.draws.is_empty() {
                    render_pass.set_vertex_buffer(0, buffer.slice(..));
                }
            }
            let mut current_pipeline: Option<(BlendMode, u8)> = None;
            let mut current_bind = None;
            let mut index = 0usize;
            while index < pass.draws.len() {
                let draw = &pass.draws[index];
                let (pipeline, pipe_kind) = match &draw.kind {
                    passes::DrawKind::Quad => (pipelines.pipeline(draw.blend, false), 0u8),
                    passes::DrawKind::QuadPixel => (pipelines.normal_pixel_pipeline(), 1u8),
                    passes::DrawKind::GroupQuad => (pipelines.pipeline(draw.blend, true), 4u8),
                    passes::DrawKind::TransitionPsc { .. } => {
                        (pipelines.psc_pipeline(draw.blend), 2)
                    }
                    passes::DrawKind::TransitionMaskNormal { pass, .. } => (
                        pipelines.transition_mask_normal_pipeline(*pass),
                        12 + *pass as u8,
                    ),
                    passes::DrawKind::TransitionPsd { .. } => {
                        (pipelines.psd_pipeline(draw.blend), 3)
                    }
                    passes::DrawKind::Aux { pipeline, .. } => match pipeline {
                        passes::AuxPipeline::LayerMerge => (pipelines.layer_merge_pipeline(), 10),
                        passes::AuxPipeline::Composite => (pipelines.composite_pipeline(), 6),
                        passes::AuxPipeline::Lerp => (pipelines.lerp_pipeline(), 7),
                        passes::AuxPipeline::Transition => {
                            (pipelines.anchor_transition_pipeline(), 11)
                        }
                        passes::AuxPipeline::Transform => (pipelines.transform_pipeline(), 8),
                        passes::AuxPipeline::Resample => (pipelines.resample_pipeline(), 9),
                    },
                };
                let pipeline = pipeline.ok_or_else(|| {
                    Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail(
                        format!(
                            "missing the {} pipeline for blend {}",
                            draw.blend.name(),
                            if pipe_kind == 0 { "" } else { "surface write" }
                        ),
                    )
                })?;
                let key = (draw.blend, pipe_kind);
                if current_pipeline != Some(key) {
                    render_pass.set_pipeline(pipeline);
                    current_pipeline = Some(key);
                }
                let bind = match &draw.kind {
                    passes::DrawKind::TransitionPsc { bind_index }
                    | passes::DrawKind::TransitionMaskNormal { bind_index, .. }
                    | passes::DrawKind::TransitionPsd { bind_index } => {
                        &plan.transition_bind_groups[*bind_index as usize]
                    }
                    passes::DrawKind::Aux { bind_index, .. } => {
                        &plan.aux_bind_groups[*bind_index as usize]
                    }
                    passes::DrawKind::Quad
                    | passes::DrawKind::QuadPixel
                    | passes::DrawKind::GroupQuad => pipelines
                        .bind_group(draw.texture_id, draw.filter)
                        .ok_or_else(|| {
                            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                                .with_detail(format!(
                                    "missing the bind group for texture {} / {:?}",
                                    draw.texture_id, draw.filter
                                ))
                        })?,
                };
                let bind_key = match &draw.kind {
                    passes::DrawKind::TransitionPsc { bind_index }
                    | passes::DrawKind::TransitionMaskNormal { bind_index, .. }
                    | passes::DrawKind::TransitionPsd { bind_index } => {
                        (u64::MAX - u64::from(*bind_index), draw.filter)
                    }
                    passes::DrawKind::Aux { bind_index, .. } => {
                        (u64::MAX / 2 - u64::from(*bind_index), draw.filter)
                    }
                    passes::DrawKind::Quad
                    | passes::DrawKind::QuadPixel
                    | passes::DrawKind::GroupQuad => (draw.texture_id, draw.filter),
                };
                if current_bind != Some(bind_key) {
                    render_pass.set_bind_group(0, bind, &[]);
                    current_bind = Some(bind_key);
                }

                if matches!(draw.kind, passes::DrawKind::Aux { .. }) {
                    render_pass.draw(0..3, 0..1);
                    draw_calls += 1;
                    index += 1;
                } else if matches!(
                    draw.kind,
                    passes::DrawKind::Quad | passes::DrawKind::GroupQuad
                ) {
                    let mut end = index + 1;
                    while end < pass.draws.len() {
                        let next = &pass.draws[end];
                        let same_kind = matches!(
                            (&draw.kind, &next.kind),
                            (passes::DrawKind::Quad, passes::DrawKind::Quad)
                                | (passes::DrawKind::GroupQuad, passes::DrawKind::GroupQuad)
                        );
                        if same_kind
                            && next.blend == draw.blend
                            && next.texture_id == draw.texture_id
                            && next.filter == draw.filter
                        {
                            end += 1;
                        } else {
                            break;
                        }
                    }
                    let first = pass.first_vertex + (index as u32) * 6;
                    let count = ((end - index) as u32) * 6;
                    render_pass.draw(first..first + count, 0..1);
                    draw_calls += 1;
                    index = end;
                } else {
                    let first = pass.first_vertex + (index as u32) * 6;
                    render_pass.draw(first..first + 6, 0..1);
                    draw_calls += 1;
                    index += 1;
                }
            }
        }
        Ok(draw_calls)
    }

    pub(crate) fn encode_scale(
        &mut self,
        filter: ScaleFilter,
        output: Viewport,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(), Diag> {
        let screen = self.targets.screen().ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                .with_detail("display scale missing the screen source texture")
        })?;
        let source_id = screen.id;
        let source_width = screen.width;
        let source_height = screen.height;
        let source_view = screen.view.clone();

        self.pipelines.ensure_scale_pipeline(&self.ctx, filter)?;

        let param = match filter {
            ScaleFilter::Sharp => [1.25, 1.25],
            ScaleFilter::Bicubic => [2.0 / source_width as f32, 0.0],
        };
        self.pipelines.ensure_scale_bind_group(
            &self.ctx,
            source_id,
            &source_view,
            filter,
            [source_width as f32, source_height as f32],
            param,
        )?;
        self.targets
            .ensure_scale(&self.ctx, output.width, output.height, &mut self.pipelines)?;

        let pipeline = self.pipelines.scale_pipeline(filter).ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                .with_detail("missing the display scale pipeline")
        })?;
        let bind = self
            .pipelines
            .scale_bind_group(
                source_id,
                filter,
                [source_width as f32, source_height as f32],
                param,
            )
            .ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail("missing the display scale bind group")
            })?;
        let target = self.targets.scale().ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                .with_detail("missing the display scale target")
        })?;

        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &target.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu display scale"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        render_pass.set_pipeline(pipeline);
        render_pass.set_bind_group(0, bind, &[]);
        render_pass.draw(0..6, 0..1);
        Ok(())
    }
}
