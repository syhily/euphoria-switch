mod exact;

use yu_diag::Diag;
use yu_gfx::BlendMode;

use crate::wgpu::WgpuRenderer;
use crate::wgpu::device;
use crate::wgpu::frame::passes;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::render::encode::CommandPassEncodeCtx;
use crate::wgpu::render::encode::encode_command_pass;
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
                &self.gpu.pipelines,
                pass,
                CommandPassEncodeCtx {
                    encoder,
                    plan,
                    gpu: &self.gpu.gpu_textures,
                    targets: &self.gpu.targets,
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
        let targets = &self.gpu.targets;
        let gpu = &self.gpu.gpu_textures;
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
            Some(PlannedTarget::Screen) => self.gpu.targets.screen().map(|target| &target.view).ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail("missing the screen target")
            }),
            Some(PlannedTarget::Offscreen(id)) => {
                self.gpu
                    .targets
                    .offscreen(id)
                    .map(|target| &target.view)
                    .ok_or_else(|| {
                        Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                            .with_detail(format!("missing offscreen target {}", id.display()))
                    })
            }
            Some(PlannedTarget::Surface(id)) => resolve_view_in(plan, &self.gpu.targets, &self.gpu.gpu_textures, *id)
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

    fn encode_quad_draw_run(
        &self,
        plan: &passes::FramePlan,
        pass: &passes::PlannedPass,
        index: usize,
        next_load: wgpu::LoadOp<wgpu::Color>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(u64, usize), Diag> {
        let target_view = self.planned_target_view(plan, pass)?;
        let pipelines = &self.gpu.pipelines;
        let vertex_buffer = self.vertex_buffer.as_ref().map(|slot| &slot.buffer);
        encode_quad_draw_run(
            QuadDrawRun {
                pipelines,
                vertex_buffer,
                target_view,
                plan,
                pass,
                index,
                next_load,
            },
            encoder,
        )
    }
}

pub(in crate::wgpu) struct QuadDrawRun<'a> {
    pub pipelines: &'a crate::wgpu::pipelines::PipelineCache,
    pub vertex_buffer: Option<&'a wgpu::Buffer>,
    pub target_view: &'a wgpu::TextureView,
    pub plan: &'a passes::FramePlan,
    pub pass: &'a passes::PlannedPass,
    pub index: usize,
    pub next_load: wgpu::LoadOp<wgpu::Color>,
}

pub(in crate::wgpu) fn encode_quad_draw_run(
    run: QuadDrawRun<'_>,
    encoder: &mut wgpu::CommandEncoder,
) -> Result<(u64, usize), Diag> {
    let QuadDrawRun {
        pipelines,
        vertex_buffer,
        target_view,
        plan,
        pass,
        index,
        next_load,
    } = run;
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
    let mut current_pipeline: Option<(BlendMode, bool, bool, RenderKey)> = None;
    let mut current_bind = None;
    let mut current_constant: Option<f32> = None;
    let mut current_tint: Option<[u8; 3]> = None;
    while index < pass.draws.len() && pass.draws[index].exact.is_none() {
        let draw = &pass.draws[index];
        let key = match &draw.kind {
            passes::DrawKind::Quad | passes::DrawKind::GroupQuad if draw.constant_blend => RenderKey::ConstantBlend,
            passes::DrawKind::Quad | passes::DrawKind::GroupQuad => RenderKey::Quad(draw.blend, draw.pixel_alpha),
            passes::DrawKind::Glyph { over } => RenderKey::Glyph {
                over: *over,
                mask: false,
            },
            passes::DrawKind::GlyphMask { over, .. } => RenderKey::Glyph {
                over: *over,
                mask: true,
            },
            passes::DrawKind::Aux { program, .. } => RenderKey::Program(*program),
        };
        let pipeline = pipelines.render(key).ok_or_else(|| {
            Diag::fatal(device::code::PIPELINE, yu_diag::Boundary::Platform).with_detail(format!(
                "missing the {} pipeline for blend {}",
                key.label(),
                draw.blend.name()
            ))
        })?;
        let switch = (draw.blend, draw.pixel_alpha, draw.constant_blend, key);
        if current_pipeline != Some(switch) {
            render_pass.set_pipeline(pipeline);
            current_pipeline = Some(switch);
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
                    Diag::fatal(device::code::BIND_GROUP, yu_diag::Boundary::Platform).with_detail(format!(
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
                Diag::fatal(device::code::BIND_GROUP, yu_diag::Boundary::Platform)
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
