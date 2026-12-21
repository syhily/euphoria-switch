use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_gfx::Viewport;

use crate::wgpu::ScaleFilter;
use crate::wgpu::WgpuRenderer;
use crate::wgpu::device;
use crate::wgpu::passes;
use crate::wgpu::passes::PlannedTarget;

pub(crate) struct CommandPassEncodeCtx<'p> {
    pub encoder: &'p mut wgpu::CommandEncoder,
    pub plan: &'p passes::FramePlan,
    pub gpu: &'p crate::wgpu::textures::TextureCache,
    pub targets: &'p crate::wgpu::textures::TargetSet,
}

impl WgpuRenderer {
    pub(crate) fn encode_passes(
        &mut self,
        plan: &passes::FramePlan,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<u64, Diag> {
        self.exact_composer.begin_frame();
        let mut draw_calls = 0u64;
        for pass in &plan.passes {
            draw_calls += self.encode_planned_pass(plan, pass, encoder)?;
        }
        Ok(draw_calls)
    }

    pub(crate) fn encode_planned_pass(
        &mut self,
        plan: &passes::FramePlan,
        pass: &passes::PlannedPass,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<u64, Diag> {
        self.encode_pass_clears(plan, pass, encoder)?;
        let mut draw_calls = 0u64;
        let Some(planned_target) = pass.target.as_ref() else {
            return Ok(draw_calls);
        };
        if matches!(planned_target, PlannedTarget::Commands) {
            let vertex_buffer: Option<wgpu::Buffer> = self.vertex_buffer.as_ref().map(|slot| slot.buffer.clone());
            return encode_command_pass(
                &mut self.frame_copy_bytes,
                &mut self.frame_copy_count,
                &self.pipelines,
                pass,
                CommandPassEncodeCtx {
                    encoder,
                    plan,
                    gpu: &self.gpu_textures,
                    targets: &self.targets,
                },
                vertex_buffer.as_ref(),
            );
        }
        let load = if pass.load {
            wgpu::LoadOp::Load
        } else {
            wgpu::LoadOp::Clear(pass.clear)
        };
        if !pass.batch_exact.is_empty() {
            draw_calls += self.encode_planned_batch_exact(plan, pass, encoder)?;
        }
        self.encode_empty_pass(plan, pass, load, encoder)?;
        let mut next_load = if !pass.batch_exact.is_empty() {
            wgpu::LoadOp::Load
        } else {
            load
        };
        let mut index = 0usize;
        while index < pass.draws.len() {
            if pass.draws[index].exact.is_some() {
                let (encoded, next_index) = self.encode_exact_draw_run(plan, pass, index, next_load, encoder)?;
                draw_calls += encoded;
                next_load = wgpu::LoadOp::Load;
                index = next_index;
            } else {
                let (encoded, next_index) = self.encode_quad_draw_run(plan, pass, index, next_load, encoder)?;
                draw_calls += encoded;
                next_load = wgpu::LoadOp::Load;
                index = next_index;
            }
        }
        Ok(draw_calls)
    }

    fn encode_empty_pass(
        &self,
        plan: &passes::FramePlan,
        pass: &passes::PlannedPass,
        load: wgpu::LoadOp<wgpu::Color>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(), Diag> {
        if pass.draws.is_empty() && pass.batch_exact.is_empty() {
            let target_view = self.planned_target_view(plan, pass)?;
            let attachments = [Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load,
                    store: wgpu::StoreOp::Store,
                },
            })];
            drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                multiview_mask: None,
                label: Some("yu-backend-wgpu pass empty"),
                color_attachments: &attachments,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            }));
        }
        Ok(())
    }

    fn encode_pass_clears(
        &self,
        plan: &passes::FramePlan,
        pass: &passes::PlannedPass,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(), Diag> {
        let targets = &self.targets;
        let gpu = &self.gpu_textures;
        for id in &pass.clear_targets {
            let Some(view) = resolve_view_in(plan, targets, gpu, *id) else {
                return Err(Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail(format!("clear target {id} missing")));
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
            let Some(view) = resolve_view_in(plan, targets, gpu, *id) else {
                return Err(Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail(format!("solid clear target {id} missing")));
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
        Ok(())
    }

    fn planned_target_view<'a>(
        &'a self,
        plan: &'a passes::FramePlan,
        pass: &passes::PlannedPass,
    ) -> Result<&'a wgpu::TextureView, Diag> {
        match pass.target.as_ref() {
            Some(PlannedTarget::Screen) => self.targets.screen().map(|target| &target.view).ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail("missing the screen target")
            }),
            Some(PlannedTarget::Offscreen(id)) => {
                self.targets.offscreen(id).map(|target| &target.view).ok_or_else(|| {
                    Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                        .with_detail(format!("missing offscreen target {}", id.display()))
                })
            }
            Some(PlannedTarget::Surface(id)) => resolve_view_in(plan, &self.targets, &self.gpu_textures, *id)
                .ok_or_else(|| {
                    Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                        .with_detail(format!("missing layer surface {id}"))
                }),
            Some(PlannedTarget::Commands) | None => {
                Err(Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail("pass has no draw target"))
            }
        }
    }

    fn encode_planned_batch_exact(
        &mut self,
        plan: &passes::FramePlan,
        pass: &passes::PlannedPass,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<u64, Diag> {
        let target_view = self.planned_target_view(plan, pass)?;
        let targets = &self.targets;
        let gpu = &self.gpu_textures;
        let dst_key = match pass.target.as_ref() {
            Some(PlannedTarget::Surface(id)) => *id,
            _ => 0,
        };
        let dst_tex = resolve_dst_texture(plan, targets, gpu, pass.target.as_ref()).ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                .with_detail("batch exact target texture missing")
        })?;
        let (scratch_tex, scratch_view, scratch_key) =
            self.exact_composer
                .ensure_sequence_scratch(&self.ctx, dst_tex.width(), dst_tex.height());
        let clear = if pass.load { None } else { Some(pass.clear) };
        Ok(self
            .exact_composer
            .encode_sequence(
                &self.ctx,
                encoder,
                &crate::wgpu::exact_compose::ExactSequenceSurface {
                    tex: dst_tex,
                    view: target_view,
                    key: dst_key,
                },
                &crate::wgpu::exact_compose::ExactSequenceSurface {
                    tex: &scratch_tex,
                    view: &scratch_view,
                    key: scratch_key,
                },
                clear,
                &pass.batch_exact,
            )
            .0)
    }

    fn encode_exact_draw_run(
        &mut self,
        plan: &passes::FramePlan,
        pass: &passes::PlannedPass,
        index: usize,
        next_load: wgpu::LoadOp<wgpu::Color>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(u64, usize), Diag> {
        let target_view = self.planned_target_view(plan, pass)?;
        let targets = &self.targets;
        let gpu = &self.gpu_textures;
        let mut draw_calls = 0u64;
        let (dst_tex, dst_key) = self.exact_target_info(plan, pass)?;
        let mut items = Vec::new();
        let mut scan = index;
        while scan < pass.draws.len() {
            let Some(exact) = pass.draws[scan].exact.as_ref() else {
                break;
            };
            if let Some(item) = exact_batch_item(plan, targets, gpu, dst_tex.width(), dst_tex.height(), exact) {
                items.push(item);
            }
            scan += 1;
        }

        let clear = if let wgpu::LoadOp::Clear(color) = next_load {
            Some(color)
        } else {
            None
        };
        let (scratch_tex, scratch_view, scratch_key) =
            self.exact_composer
                .ensure_sequence_scratch(&self.ctx, dst_tex.width(), dst_tex.height());
        let (encoded, _, _) = self.exact_composer.encode_sequence(
            &self.ctx,
            encoder,
            &crate::wgpu::exact_compose::ExactSequenceSurface {
                tex: dst_tex,
                view: target_view,
                key: dst_key,
            },
            &crate::wgpu::exact_compose::ExactSequenceSurface {
                tex: &scratch_tex,
                view: &scratch_view,
                key: scratch_key,
            },
            clear,
            &items,
        );
        draw_calls += encoded;
        if items.is_empty()
            && let Some(color) = clear
        {
            let attachments = [Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(color),
                    store: wgpu::StoreOp::Store,
                },
            })];
            drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                multiview_mask: None,
                label: Some("yu-backend-wgpu pass clear"),
                color_attachments: &attachments,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            }));
        }
        Ok((draw_calls, scan))
    }

    fn encode_quad_draw_run(
        &self,
        plan: &passes::FramePlan,
        pass: &passes::PlannedPass,
        index: usize,
        next_load: wgpu::LoadOp<wgpu::Color>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(u64, usize), Diag> {
        let target_view = self.planned_target_view(plan, pass)?;
        let pipelines = &self.pipelines;
        let vertex_buffer = self.vertex_buffer.as_ref().map(|slot| &slot.buffer);
        let mut draw_calls = 0u64;
        let mut index = index;
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: target_view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: next_load,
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
            render_pass.set_vertex_buffer(0, buffer.slice(..));
        }
        let mut current_pipeline: Option<(BlendMode, u8)> = None;
        let mut current_bind = None;
        while index < pass.draws.len() && pass.draws[index].exact.is_none() {
            let draw = &pass.draws[index];
            let (pipeline, pipe_kind) = match &draw.kind {
                passes::DrawKind::Quad => (pipelines.pipeline(draw.blend, false), 0u8),
                passes::DrawKind::GroupQuad => (pipelines.pipeline(draw.blend, true), 4u8),
                passes::DrawKind::Aux { pipeline, .. } => match pipeline {
                    passes::AuxPipeline::LayerMerge => (pipelines.layer_merge_pipeline(), 10),
                    passes::AuxPipeline::Composite => (pipelines.composite_pipeline(), 6),
                    passes::AuxPipeline::Lerp => (pipelines.lerp_pipeline(), 7),
                    passes::AuxPipeline::Transition => (pipelines.anchor_transition_pipeline(), 11),
                    passes::AuxPipeline::Transform => (pipelines.transform_pipeline(), 8),
                    passes::AuxPipeline::Resample => (pipelines.resample_pipeline(), 9),
                },
            };
            let pipeline = pipeline.ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail(format!(
                    "missing the {} pipeline for blend {}",
                    draw.blend.name(),
                    if pipe_kind == 0 { "" } else { "surface write" }
                ))
            })?;
            let key = (draw.blend, pipe_kind);
            if current_pipeline != Some(key) {
                render_pass.set_pipeline(pipeline);
                current_pipeline = Some(key);
            }
            let bind = match &draw.kind {
                passes::DrawKind::Aux { bind_index, .. } => &plan.aux_bind_groups[*bind_index as usize],
                passes::DrawKind::Quad | passes::DrawKind::GroupQuad => {
                    pipelines.bind_group(draw.texture_id, draw.filter).ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail(format!(
                            "missing the bind group for texture {} / {:?}",
                            draw.texture_id, draw.filter
                        ))
                    })?
                }
            };
            let bind_key = match &draw.kind {
                passes::DrawKind::Aux { bind_index, .. } => (u64::MAX / 2 - u64::from(*bind_index), draw.filter),
                passes::DrawKind::Quad | passes::DrawKind::GroupQuad => (draw.texture_id, draw.filter),
            };
            if current_bind != Some(bind_key) {
                render_pass.set_bind_group(0, bind, &[]);
                current_bind = Some(bind_key);
            }
            if matches!(draw.kind, passes::DrawKind::Aux { .. }) {
                render_pass.draw(0..3, 0..1);
                draw_calls += 1;
                index += 1;
            } else if matches!(draw.kind, passes::DrawKind::Quad | passes::DrawKind::GroupQuad) {
                let mut end = index + 1;
                while end < pass.draws.len() {
                    let next = &pass.draws[end];
                    if next.exact.is_some() {
                        break;
                    }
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
        drop(render_pass);
        Ok((draw_calls, index))
    }

    fn exact_target_info<'a>(
        &'a self,
        plan: &'a passes::FramePlan,
        pass: &passes::PlannedPass,
    ) -> Result<(&'a wgpu::Texture, u64), Diag> {
        let targets = &self.targets;
        let gpu = &self.gpu_textures;
        let dst_key = match pass.target.as_ref() {
            Some(PlannedTarget::Screen) => targets.screen().map_or(0, |t| t.id),
            Some(PlannedTarget::Offscreen(id)) => targets.offscreen(id).map_or(0, |t| t.id),
            Some(PlannedTarget::Surface(id)) => *id,
            Some(PlannedTarget::Commands) | None => 0,
        };
        let dst_tex = resolve_dst_texture(plan, targets, gpu, pass.target.as_ref()).ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                .with_detail("exact draw target texture missing")
        })?;
        Ok((dst_tex, dst_key))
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
            .scale_bind_group(source_id, filter, [source_width as f32, source_height as f32], param)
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

fn resolve_dst_texture<'a>(
    plan: &'a passes::FramePlan,
    targets: &'a crate::wgpu::textures::TargetSet,
    gpu: &'a crate::wgpu::textures::TextureCache,
    target: Option<&passes::PlannedTarget>,
) -> Option<&'a wgpu::Texture> {
    match target {
        Some(passes::PlannedTarget::Screen) => targets.screen().map(|t| &t.texture),
        Some(passes::PlannedTarget::Offscreen(id)) => targets.offscreen(id).map(|t| &t.texture),
        Some(passes::PlannedTarget::Surface(id)) => plan
            .textures
            .get(id)
            .or_else(|| targets.texture_by_id(*id))
            .or_else(|| gpu.get(*id).map(|g| &g.texture)),
        Some(passes::PlannedTarget::Commands) | None => None,
    }
}

fn resolve_view_in<'a>(
    plan: &'a passes::FramePlan,
    targets: &'a crate::wgpu::textures::TargetSet,
    gpu: &'a crate::wgpu::textures::TextureCache,
    id: u64,
) -> Option<&'a wgpu::TextureView> {
    plan.views
        .get(&id)
        .or_else(|| gpu.get(id).map(|texture| &texture.view))
        .or_else(|| targets.view_by_id(id))
}

fn encode_command_pass(
    frame_copy_bytes: &mut u64,
    frame_copy_count: &mut u64,
    pipelines: &crate::wgpu::PipelineCache,
    pass: &passes::PlannedPass,
    params: CommandPassEncodeCtx<'_>,
    vertex_buffer: Option<&wgpu::Buffer>,
) -> Result<u64, Diag> {
    let CommandPassEncodeCtx {
        encoder,
        plan,
        gpu,
        targets,
    } = params;
    let draw_calls = 0u64;

    for blit in &pass.blits {
        let source = resolve_tex_in(plan, targets, gpu, blit.source_id).ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail(format!(
                "blit({}) source texture {} missing",
                blit.label, blit.source_id
            ))
        })?;
        let dest = resolve_tex_in(plan, targets, gpu, blit.dest_id).ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                .with_detail(format!("blit({}) target texture {} missing", blit.label, blit.dest_id))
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
        *frame_copy_bytes = (*frame_copy_bytes).saturating_add(
            u64::from(blit.width)
                .saturating_mul(u64::from(blit.height))
                .saturating_mul(8),
        );
        *frame_copy_count += 1;
    }
    for paint in &pass.paints {
        let Some(view) = resolve_view_in(plan, targets, gpu, paint.target_id) else {
            return Err(Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                .with_detail(format!("fill target {} missing", paint.target_id)));
        };
        let pipeline = pipelines.paint_pipeline(paint.alpha_only).ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail("fill pipeline missing")
        })?;
        let bind = pipelines
            .paint_bind_group(paint.alpha_only, paint.color)
            .ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail("fill bind group missing")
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
    Ok(draw_calls)
}

fn resolve_tex_in<'a>(
    plan: &'a passes::FramePlan,
    targets: &'a crate::wgpu::textures::TargetSet,
    gpu: &'a crate::wgpu::textures::TextureCache,
    id: u64,
) -> Option<&'a wgpu::Texture> {
    plan.textures
        .get(&id)
        .or_else(|| gpu.get(id).map(|texture| &texture.texture))
        .or_else(|| targets.texture_by_id(id))
}

fn exact_batch_item(
    plan: &passes::FramePlan,
    targets: &crate::wgpu::textures::TargetSet,
    gpu: &crate::wgpu::textures::TextureCache,
    dst_w: u32,
    dst_h: u32,
    exact: &passes::ExactDrawParams,
) -> Option<crate::wgpu::exact_compose::ExactBatchItem> {
    if exact.layer_a <= 0 || exact.clip_w == 0 || exact.clip_h == 0 {
        return None;
    }
    let has_mask = exact.mask_tex_id.is_some() && exact.mask_size.0 > 0 && exact.mask_size.1 > 0;
    if has_mask && exact.t == 0 {
        return None;
    }
    let mask_active = has_mask && exact.t != 0 && exact.t < 256;
    let mask_view = if mask_active {
        exact
            .mask_tex_id
            .and_then(|mid| resolve_view_in(plan, targets, gpu, mid))
    } else {
        None
    };
    let params = crate::wgpu::exact_compose::exact_gpu_params(dst_w, dst_h, exact, mask_view);
    Some(crate::wgpu::exact_compose::ExactBatchItem {
        params,
        src_key: exact.src_key,
        src_view: exact.src_view.clone(),
        mask_key: exact.mask_tex_id.unwrap_or(0),
        mask_view: mask_view.cloned(),
    })
}
