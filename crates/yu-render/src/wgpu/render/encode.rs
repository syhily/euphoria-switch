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
        let vertex_buffer: Option<wgpu::Buffer> = self.vertex_buffer.as_ref().map(|slot| slot.buffer.clone());
        let mut draw_calls = 0u64;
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
        let Some(planned_target) = pass.target.as_ref() else {
            return Ok(draw_calls);
        };
        if matches!(planned_target, PlannedTarget::Commands) {
            return encode_command_pass(
                &mut self.frame_copy_bytes,
                &mut self.frame_copy_count,
                &self.pipelines,
                pass,
                CommandPassEncodeCtx {
                    encoder,
                    plan,
                    gpu,
                    targets,
                },
                vertex_buffer.as_ref(),
            );
        }
        let pipelines = &self.pipelines;
        let target_view: &wgpu::TextureView = match planned_target {
            PlannedTarget::Screen => targets.screen().map(|target| &target.view).ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail("missing the screen target")
            })?,
            PlannedTarget::Offscreen(id) => targets.offscreen(id).map(|target| &target.view).ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail(format!("missing offscreen target {}", id.display()))
            })?,
            PlannedTarget::Surface(id) => resolve_view_in(plan, targets, gpu, *id).ok_or_else(|| {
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
        if pass.draws.is_empty() {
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
        let mut next_load = load;
        let mut index = 0usize;
        while index < pass.draws.len() {
            if pass.draws[index].exact.is_some() {
                if let wgpu::LoadOp::Clear(color) = next_load {
                    let attachments = [Some(wgpu::RenderPassColorAttachment {
                        view: target_view,
                        depth_slice: None,
                        resolve_target: None,
                        ops: wgpu::Operations {
                            load: wgpu::LoadOp::Clear(color),
                            store: wgpu::StoreOp::Store,
                        },
                    })];
                    let clear_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                        multiview_mask: None,
                        label: Some("yu-backend-wgpu pass clear"),
                        color_attachments: &attachments,
                        depth_stencil_attachment: None,
                        timestamp_writes: None,
                        occlusion_query_set: None,
                    });
                    drop(clear_pass);
                }
                let exact = pass.draws[index].exact.as_ref().unwrap();
                draw_calls += Self::encode_exact_draw(
                    ExactDrawContext {
                        exact_composer: &self.exact_composer,
                        ctx: &self.ctx,
                        plan,
                        pass,
                        targets: &self.targets,
                        gpu: &self.gpu_textures,
                        encoder,
                    },
                    exact,
                )?;
                next_load = wgpu::LoadOp::Load;
                index += 1;
                continue;
            }
            let attachments = [Some(wgpu::RenderPassColorAttachment {
                view: target_view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: next_load,
                    store: wgpu::StoreOp::Store,
                },
            })];
            next_load = wgpu::LoadOp::Load;
            let mut render_pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
                multiview_mask: None,
                label: Some("yu-backend-wgpu pass"),
                color_attachments: &attachments,
                depth_stencil_attachment: None,
                timestamp_writes: None,
                occlusion_query_set: None,
            });
            if let Some(ref buffer) = vertex_buffer {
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
        }
        Ok(draw_calls)
    }

    fn encode_exact_draw(env: ExactDrawContext<'_>, exact: &passes::ExactDrawParams) -> Result<u64, Diag> {
        let ExactDrawContext {
            exact_composer,
            ctx,
            plan,
            pass,
            targets,
            gpu,
            encoder,
        } = env;
        if exact.layer_a <= 0 || exact.clip_w == 0 || exact.clip_h == 0 {
            return Ok(0);
        }
        let has_mask = exact.mask_tex_id.is_some() && exact.mask_size.0 > 0 && exact.mask_size.1 > 0;
        if has_mask && exact.t == 0 {
            return Ok(0);
        }
        let dst_key = match pass.target.as_ref() {
            Some(PlannedTarget::Screen) => targets.screen().map_or(0, |t| t.id),
            Some(PlannedTarget::Offscreen(id)) => targets.offscreen(id).map_or(0, |t| t.id),
            Some(PlannedTarget::Surface(id)) => *id,
            Some(PlannedTarget::Commands) | None => 0,
        };
        let dst_view = resolve_view_in(plan, targets, gpu, dst_key).or_else(|| match pass.target.as_ref() {
            Some(PlannedTarget::Screen) => targets.screen().map(|t| &t.view),
            Some(PlannedTarget::Offscreen(id)) => targets.offscreen(id).map(|t| &t.view),
            _ => None,
        });
        let (dst_tex, dst_view) = match (resolve_dst_texture(plan, targets, gpu, pass.target.as_ref()), dst_view) {
            (Some(t), Some(v)) => (t, v),
            _ => {
                return Err(Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail("exact draw target texture missing"));
            }
        };
        let src_view = &exact.src_view;
        let mask_active = has_mask && exact.t != 0 && exact.t < 256;
        let mask_view = if mask_active {
            exact
                .mask_tex_id
                .and_then(|mid| resolve_view_in(plan, targets, gpu, mid))
        } else {
            None
        };
        let (mask_w, mask_h) = if mask_view.is_some() { exact.mask_size } else { (0, 0) };

        let mut flags = 0u32;
        if exact.pixel_alpha {
            flags |= 1;
        }
        if mask_view.is_some() {
            flags |= 2;
        }
        if exact.draw_w < 0.0 {
            flags |= 4;
        }
        if exact.draw_h < 0.0 {
            flags |= 8;
        }
        if exact.linear_filter {
            flags |= 16;
        }
        if exact.mask_flags & 1 != 0 {
            flags |= 32;
        }
        if exact.mask_flags & 2 != 0 {
            flags |= 64;
        }
        if exact.mask_flags & 4 != 0 {
            flags |= 128;
        }
        let left = if exact.draw_w < 0.0 {
            exact.x + exact.draw_w
        } else {
            exact.x
        };
        let top = if exact.draw_h < 0.0 {
            exact.y + exact.draw_h
        } else {
            exact.y
        };
        let integral = left.fract() == 0.0
            && top.fract() == 0.0
            && exact.draw_w.abs().fract() == 0.0
            && exact.draw_h.abs().fract() == 0.0;
        if integral {
            flags |= 512;
        }
        let params = crate::wgpu::exact_compose::ExactGpuParams {
            dst_w: dst_tex.width(),
            dst_h: dst_tex.height(),
            src_tex_w: exact.src_size.0,
            src_tex_h: exact.src_size.1,
            mask_tex_w: mask_w,
            mask_tex_h: mask_h,
            clip_x0: exact.clip_x0,
            clip_y0: exact.clip_y0,
            clip_w: exact.clip_w,
            clip_h: exact.clip_h,
            layer_a: i32::from(exact.layer_a),
            mode_code: u32::from(exact.mode_code),
            flags,
            t: exact.t,
            ta: exact.ta,
            pad0: 0,
            left: exact.x as f32,
            top: exact.y as f32,
            dest_w: exact.draw_w as f32,
            dest_h: exact.draw_h as f32,
            uv0: exact.uv[0],
            uv1: exact.uv[1],
            uv2: exact.uv[2],
            uv3: exact.uv[3],
        };
        exact_composer.encode_draw(
            ctx,
            encoder,
            crate::wgpu::exact_compose::ExactDrawCall {
                dst_tex,
                dst_view,
                dst_key,
                src_view,
                src_key: exact.src_key,
                mask_view,
                mask_key: exact.mask_tex_id.unwrap_or(0),
                params,
            },
        );
        Ok(1)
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

struct ExactDrawContext<'a> {
    exact_composer: &'a crate::wgpu::exact_compose::ExactComposer,
    ctx: &'a crate::wgpu::device::GpuContext,
    plan: &'a passes::FramePlan,
    pass: &'a passes::PlannedPass,
    targets: &'a crate::wgpu::textures::TargetSet,
    gpu: &'a crate::wgpu::textures::TextureCache,
    encoder: &'a mut wgpu::CommandEncoder,
}
