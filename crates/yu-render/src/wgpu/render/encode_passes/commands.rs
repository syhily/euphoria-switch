use yu_diag::Diag;

use crate::wgpu::WgpuRenderer;
use crate::wgpu::passes;

impl WgpuRenderer {
    pub(crate) fn encode_command_pass(
        &mut self,
        pass: &passes::PlannedPass,
        encoder: &mut wgpu::CommandEncoder,
        plan: &passes::FramePlan,
        gpu: &crate::wgpu::textures::TextureCache,
        targets: &crate::wgpu::textures::TargetSet,
    ) -> Result<u64, Diag> {
        let mut draw_calls = 0u64;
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

        for blit in &pass.blits {
            let source = resolve_texture(blit.source_id).ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail(format!(
                    "blit({}) source texture {} missing",
                    blit.label, blit.source_id
                ))
            })?;
            let dest = resolve_texture(blit.dest_id).ok_or_else(|| {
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
            (*frame_copy_bytes) = (*frame_copy_bytes).saturating_add(
                u64::from(blit.width)
                    .saturating_mul(u64::from(blit.height))
                    .saturating_mul(8),
            );
            (*frame_copy_count) += 1;
        }
        for paint in &pass.paints {
            let Some(view) = resolve_view(paint.target_id) else {
                return Err(Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail(format!("fill target {} missing", paint.target_id)));
            };
            let pipeline = pipelines.paint_pipeline(paint.alpha_only).ok_or_else(|| {
                Diag::fatal(device::code::TARGET, yu_diag::Boundary::Platform).with_detail("fill pipeline missing")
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
        return Ok(draw_calls);
    }
}
