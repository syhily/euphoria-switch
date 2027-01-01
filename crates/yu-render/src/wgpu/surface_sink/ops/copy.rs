use std::rc::Rc;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::FrozenSurface;
use yu_gfx::surface::Texture;
use yu_gfx::surface::session::GpuSurface;
use yu_shader::plan::Program;

use crate::wgpu::frame::passes::BlitCmd;
use crate::wgpu::frame::passes::FramePlan;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::pipelines::CompositeBindParams;
use crate::wgpu::pipelines::LayerMergeBindParams;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::render::encode::CommandPassEncodeCtx;
use crate::wgpu::render::encode::encode_command_pass;
use crate::wgpu::surface_sink::ops::paint::clip_axis;
use crate::wgpu::surface_sink::shared::SinkShared;

impl SinkShared {
    pub(crate) fn copy_crop(
        &mut self,
        source: &Rc<FrozenSurface>,
        pixels: Option<&Texture>,
        region: yu_gfx::CopyRegion,
        display: yu_gfx::SizeU32,
    ) -> Result<GpuSurface, Diag> {
        let FrozenSurface::Asset(asset) = &**source else {
            return Err(Diag::recoverable("gpu.surface_sink.source", Boundary::Platform)
                .with_detail("only pixel-backed surfaces execute on the gpu"));
        };
        if display.width == 0 || display.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size copy keeps the cpu kernel"));
        }
        let base = self.input_texture(source, pixels)?;
        let canvas = source.canvas();
        let ((origin_x, origin_y), covered) = asset.region();
        let (x, y, x2, y2) = region.resolve(canvas.width, canvas.height);
        let (dx, width) = clip_axis(x, x2, covered.width);
        let (dy, height) = clip_axis(y, y2, covered.height);
        let out = self.acquire(display.width, display.height, "surface sink copy")?;
        let mut plan = FramePlan::default();
        plan.textures.insert(out.id, out.texture.clone());
        plan.textures.insert(base.id, base.texture.clone());
        plan.views.insert(out.id, out.view.clone());
        let SinkShared {
            ctx,
            pipelines,
            gpu,
            targets,
            encoder,
            ..
        } = self;
        let encoder = encoder.get_or_insert_with(|| {
            ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
                label: Some("yu-backend-wgpu surface sink"),
            })
        });
        let attachments = [Some(wgpu::RenderPassColorAttachment {
            view: &out.view,
            depth_slice: None,
            resolve_target: None,
            ops: wgpu::Operations {
                load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                store: wgpu::StoreOp::Store,
            },
        })];
        drop(encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("yu-backend-wgpu surface sink copy clear"),
            color_attachments: &attachments,
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        }));
        if width > 0 && height > 0 {
            let pass = PlannedPass {
                target: Some(PlannedTarget::Commands),
                blits: vec![BlitCmd {
                    label: "surface sink copy",
                    source_id: base.id,
                    dest_id: out.id,
                    src_origin: (origin_x + dx, origin_y + dy),
                    dst_origin: (0, 0),
                    width,
                    height,
                }],
                ..PlannedPass::default()
            };
            encode_command_pass(
                &mut 0,
                &mut 0,
                pipelines,
                &pass,
                CommandPassEncodeCtx {
                    encoder,
                    plan: &plan,
                    gpu,
                    targets,
                },
                None,
            )?;
        }
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, display, display);
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }

    pub(crate) fn merge(
        &mut self,
        lower: &Rc<FrozenSurface>,
        lower_pixels: Option<&Texture>,
        upper: &Rc<FrozenSurface>,
        upper_pixels: Option<&Texture>,
        blend: yu_gfx::surface::merge::Blend,
    ) -> Result<GpuSurface, Diag> {
        let canvas = lower.canvas();
        if canvas.width == 0 || canvas.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size merge keeps the cpu kernel"));
        }
        let lower_tex = self.input_texture(lower, lower_pixels)?;
        let upper_tex = self.input_texture(upper, upper_pixels)?;
        let out = self.acquire(canvas.width, canvas.height, "surface sink merge")?;
        let src_alpha = blend.src_alpha.clamp(0, 256);
        let dst_alpha = blend.dst_alpha.clamp(0, 256);
        let (dx, dy) = (blend.offset.0 as i32, blend.offset.1 as i32);
        let (program, bind) = if blend.second {
            self.pipelines
                .ensure_render(&self.ctx, RenderKey::Program(Program::Composite))?;
            (
                Program::Composite,
                self.pipelines.create_composite_bind_group(
                    &self.ctx,
                    &lower_tex.view,
                    &upper_tex.view,
                    CompositeBindParams {
                        mode: 0,
                        src_layer_alpha: src_alpha,
                        dst_layer_alpha: dst_alpha,
                        dx,
                        dy,
                    },
                    lower_tex.id,
                    upper_tex.id,
                )?,
            )
        } else {
            self.pipelines
                .ensure_render(&self.ctx, RenderKey::Program(Program::Merge))?;
            (
                Program::Merge,
                self.pipelines.create_layer_merge_bind_group(
                    &self.ctx,
                    &lower_tex.view,
                    &upper_tex.view,
                    LayerMergeBindParams {
                        src_layer_alpha: src_alpha,
                        dst_layer_alpha: 256,
                        origin: (0, 0),
                        dx,
                        dy,
                    },
                    lower_tex.id,
                    upper_tex.id,
                )?,
            )
        };
        self.draw_fullscreen(&out, program, &bind)?;
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, canvas, lower.size());
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: None,
        })
    }
}
