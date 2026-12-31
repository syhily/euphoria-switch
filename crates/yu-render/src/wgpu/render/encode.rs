pub(in crate::wgpu) mod pass;

use yu_diag::Diag;
use yu_gfx::Viewport;

use crate::wgpu::ScaleFilter;
use crate::wgpu::WgpuRenderer;
use crate::wgpu::device;
use crate::wgpu::frame::passes;
use crate::wgpu::pipelines::RenderKey;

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
        if let Some(composer) = &self.exact_composer {
            composer.begin_frame();
        }
        let mut draw_calls = 0u64;
        for pass in &plan.passes {
            draw_calls += self.encode_planned_pass(plan, pass, encoder)?;
        }
        Ok(draw_calls)
    }

    pub(crate) fn encode_scale(
        &mut self,
        filter: ScaleFilter,
        output: Viewport,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(), Diag> {
        let screen = self.gpu.targets.screen().ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                .with_detail("display scale missing the screen source texture")
        })?;
        let source_id = screen.id;
        let source_width = screen.width;
        let source_height = screen.height;
        let source_view = screen.view.clone();

        let key = RenderKey::Program(filter.program());
        self.gpu.pipelines.ensure_render(&self.gpu.ctx, key)?;

        let param = match filter {
            ScaleFilter::Sharp => [1.25, 1.25],
            ScaleFilter::Bicubic => [2.0 / source_width as f32, 0.0],
        };
        self.gpu.pipelines.ensure_scale_bind_group(
            &self.gpu.ctx,
            source_id,
            &source_view,
            filter,
            [source_width as f32, source_height as f32],
            param,
        )?;
        self.gpu
            .targets
            .ensure_scale(&self.gpu.ctx, output.width, output.height, &mut self.gpu.pipelines)?;

        let pipeline = self.gpu.pipelines.render(key).ok_or_else(|| {
            Diag::fatal(device::code::PIPELINE, yu_diag::Boundary::Platform)
                .with_detail("missing the display scale pipeline")
        })?;
        let bind = self
            .gpu
            .pipelines
            .scale_bind_group(source_id, filter, [source_width as f32, source_height as f32], param)
            .ok_or_else(|| {
                Diag::fatal(device::code::BIND_GROUP, yu_diag::Boundary::Platform)
                    .with_detail("missing the display scale bind group")
            })?;
        let target = self.gpu.targets.scale().ok_or_else(|| {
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

pub(in crate::wgpu) fn encode_command_pass(
    frame_copy_bytes: &mut u64,
    frame_copy_count: &mut u64,
    pipelines: &crate::wgpu::pipelines::PipelineCache,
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
        let pipeline = pipelines
            .render(RenderKey::Paint {
                alpha_only: paint.alpha_only,
            })
            .ok_or_else(|| {
                Diag::fatal(device::code::PIPELINE, yu_diag::Boundary::Platform).with_detail("fill pipeline missing")
            })?;
        let bind = pipelines
            .paint_bind_group(paint.alpha_only, paint.color)
            .ok_or_else(|| {
                Diag::fatal(device::code::BIND_GROUP, yu_diag::Boundary::Platform)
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
