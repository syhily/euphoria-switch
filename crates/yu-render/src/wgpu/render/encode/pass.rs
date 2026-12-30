use yu_diag::Diag;
use yu_gfx::BlendMode;

use crate::wgpu::WgpuRenderer;
use crate::wgpu::device;
use crate::wgpu::passes;
use crate::wgpu::passes::PlannedTarget;
use crate::wgpu::render::encode::CommandPassEncodeCtx;
use crate::wgpu::render::encode::encode_command_pass;
use crate::wgpu::render::encode::exact_batch_item;
use crate::wgpu::render::encode::resolve_dst_texture;
use crate::wgpu::render::encode::resolve_view_in;

impl WgpuRenderer {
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
        let mut next_load = if !pass.batch_exact.is_empty() || pass.prefix > 0 {
            wgpu::LoadOp::Load
        } else {
            load
        };
        let mut index = pass.prefix;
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
        let composer = self.exact_composer.as_ref().ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail("exact composer disabled")
        })?;
        let (scratch_tex, scratch_view, scratch_key) =
            composer.ensure_sequence_scratch(&self.ctx, dst_tex.width(), dst_tex.height());
        let clear = if pass.load { None } else { Some(pass.clear) };
        Ok(composer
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
        let composer = self.exact_composer.as_ref().ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail("exact composer disabled")
        })?;
        let (scratch_tex, scratch_view, scratch_key) =
            composer.ensure_sequence_scratch(&self.ctx, dst_tex.width(), dst_tex.height());
        let (encoded, _, _) = composer.encode_sequence(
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
        let mut current_pipeline: Option<(BlendMode, bool, bool, u8)> = None;
        let mut current_bind = None;
        let mut current_constant: Option<f32> = None;
        let mut current_tint: Option<[u8; 3]> = None;
        while index < pass.draws.len() && pass.draws[index].exact.is_none() {
            let draw = &pass.draws[index];
            let (pipeline, pipe_kind) = match &draw.kind {
                passes::DrawKind::Quad if draw.constant_blend => (pipelines.constant_pipeline(), 12u8),
                passes::DrawKind::Quad => (pipelines.pipeline(draw.blend, draw.pixel_alpha), 0u8),
                passes::DrawKind::GroupQuad if draw.constant_blend => (pipelines.constant_pipeline(), 12u8),
                passes::DrawKind::GroupQuad => (pipelines.pipeline(draw.blend, draw.pixel_alpha), 4u8),
                passes::DrawKind::Glyph { over: true } => (pipelines.glyph_over_pipeline(), 13u8),
                passes::DrawKind::Glyph { over: false } => (pipelines.glyph_replace_pipeline(), 14u8),
                passes::DrawKind::GlyphMask { over: true, .. } => (pipelines.glyph_mask_over_pipeline(), 15u8),
                passes::DrawKind::GlyphMask { over: false, .. } => (pipelines.glyph_mask_replace_pipeline(), 16u8),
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
            let key = (draw.blend, draw.pixel_alpha, draw.constant_blend, pipe_kind);
            if current_pipeline != Some(key) {
                render_pass.set_pipeline(pipeline);
                current_pipeline = Some(key);
            }
            if draw.constant_blend && current_constant != Some(draw.alpha) {
                let alpha = f64::from(draw.alpha);
                render_pass.set_blend_constant(wgpu::Color {
                    r: alpha,
                    g: alpha,
                    b: alpha,
                    a: alpha,
                });
                current_constant = Some(draw.alpha);
            }
            let bind = match &draw.kind {
                passes::DrawKind::Aux { bind_index, .. } => &plan.aux_bind_groups[*bind_index as usize],
                passes::DrawKind::Quad
                | passes::DrawKind::GroupQuad
                | passes::DrawKind::Glyph { .. }
                | passes::DrawKind::GlyphMask { .. } => {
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
                passes::DrawKind::Quad
                | passes::DrawKind::GroupQuad
                | passes::DrawKind::Glyph { .. }
                | passes::DrawKind::GlyphMask { .. } => (draw.texture_id, draw.filter),
            };
            if current_bind != Some(bind_key) {
                render_pass.set_bind_group(0, bind, &[]);
                current_bind = Some(bind_key);
            }
            if let passes::DrawKind::GlyphMask { tint, .. } = &draw.kind
                && current_tint != Some(*tint)
            {
                let tint_bind = pipelines.tint_bind_group(*tint).ok_or_else(|| {
                    Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                        .with_detail(format!("missing the glyph tint bind group for {tint:?}"))
                })?;
                render_pass.set_bind_group(1, tint_bind, &[]);
                current_tint = Some(*tint);
            }
            if matches!(draw.kind, passes::DrawKind::Aux { .. }) {
                render_pass.draw(0..3, 0..1);
                draw_calls += 1;
                index += 1;
            } else if matches!(
                draw.kind,
                passes::DrawKind::Quad
                    | passes::DrawKind::GroupQuad
                    | passes::DrawKind::Glyph { .. }
                    | passes::DrawKind::GlyphMask { .. }
            ) {
                let mut end = index + 1;
                while end < pass.draws.len() {
                    let next = &pass.draws[end];
                    if next.exact.is_some() {
                        break;
                    }
                    let same_kind = match (&draw.kind, &next.kind) {
                        (passes::DrawKind::Quad, passes::DrawKind::Quad)
                        | (passes::DrawKind::GroupQuad, passes::DrawKind::GroupQuad) => true,
                        (passes::DrawKind::Glyph { over: a }, passes::DrawKind::Glyph { over: b }) => a == b,
                        (
                            passes::DrawKind::GlyphMask { over: a, tint: ta },
                            passes::DrawKind::GlyphMask { over: b, tint: tb },
                        ) => a == b && ta == tb,
                        _ => false,
                    };
                    if same_kind
                        && next.blend == draw.blend
                        && next.pixel_alpha == draw.pixel_alpha
                        && next.constant_blend == draw.constant_blend
                        && (!draw.constant_blend || next.alpha == draw.alpha)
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
}
