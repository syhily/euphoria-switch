use yu_diag::Diag;

use crate::wgpu::WgpuRenderer;
use crate::wgpu::device;
use crate::wgpu::frame::passes;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::render::encode::exact_batch_item;
use crate::wgpu::render::encode::resolve_dst_texture;

impl WgpuRenderer {
    pub(super) fn encode_planned_batch_exact(
        &mut self,
        plan: &passes::FramePlan,
        pass: &passes::PlannedPass,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<u64, Diag> {
        let target_view = self.planned_target_view(plan, pass)?;
        let targets = &self.gpu.targets;
        let gpu = &self.gpu.gpu_textures;
        let dst_key = match pass.target.as_ref() {
            Some(PlannedTarget::Surface(id)) => *id,
            _ => 0,
        };
        let dst_tex = resolve_dst_texture(plan, targets, gpu, pass.target.as_ref()).ok_or_else(|| {
            Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                .with_detail("batch exact target texture missing")
        })?;
        let composer = self.exact_composer.as_ref().ok_or_else(|| {
            Diag::fatal(device::code::PIPELINE, yu_diag::Boundary::Platform).with_detail("exact composer disabled")
        })?;
        let (scratch_tex, scratch_view, scratch_key) =
            composer.ensure_sequence_scratch(&self.gpu.ctx, dst_tex.width(), dst_tex.height());
        let clear = if pass.load { None } else { Some(pass.clear) };
        Ok(composer
            .encode_sequence(
                &self.gpu.ctx,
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

    pub(super) fn encode_exact_draw_run(
        &mut self,
        plan: &passes::FramePlan,
        pass: &passes::PlannedPass,
        index: usize,
        next_load: wgpu::LoadOp<wgpu::Color>,
        encoder: &mut wgpu::CommandEncoder,
    ) -> Result<(u64, usize), Diag> {
        let target_view = self.planned_target_view(plan, pass)?;
        let targets = &self.gpu.targets;
        let gpu = &self.gpu.gpu_textures;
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
            Diag::fatal(device::code::PIPELINE, yu_diag::Boundary::Platform).with_detail("exact composer disabled")
        })?;
        let (scratch_tex, scratch_view, scratch_key) =
            composer.ensure_sequence_scratch(&self.gpu.ctx, dst_tex.width(), dst_tex.height());
        let (encoded, _, _) = composer.encode_sequence(
            &self.gpu.ctx,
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

    fn exact_target_info<'a>(
        &'a self,
        plan: &'a passes::FramePlan,
        pass: &passes::PlannedPass,
    ) -> Result<(&'a wgpu::Texture, u64), Diag> {
        let targets = &self.gpu.targets;
        let gpu = &self.gpu.gpu_textures;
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
