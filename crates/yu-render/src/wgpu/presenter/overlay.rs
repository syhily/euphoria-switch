pub(super) use yu_gfx::ViewportRect;
pub(super) use yu_gfx::fit_viewport_rect;
use yu_shader::plan::Program;

use crate::wgpu::GpuContext;
use crate::wgpu::presenter::WindowPresenter;

pub struct PresentOverlay<'a> {
    pub pipeline: &'a wgpu::RenderPipeline,
    pub bind_group: &'a wgpu::BindGroup,
    pub viewport: Option<(f32, f32, f32, f32)>,
}

impl WindowPresenter {
    pub fn overlay_pipeline(&self, ctx: &GpuContext) -> Result<wgpu::RenderPipeline, String> {
        let layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("window overlay layout"),
            bind_group_layouts: &[Some(&self.bind_group_layout)],
            immediate_size: 0,
        });
        let modules = ctx.create_program_shader_module(Program::Present);
        Self::pipeline(
            ctx,
            &layout,
            &modules,
            self.config.format,
            wgpu::BlendState::PREMULTIPLIED_ALPHA_BLENDING,
        )
    }

    pub fn overlay_binding(&self, ctx: &GpuContext, texture: &wgpu::Texture) -> wgpu::BindGroup {
        self.make_bind_group(ctx, texture, "window overlay")
    }

    pub fn present_with_overlay(
        &mut self,
        ctx: &GpuContext,
        screen: Option<(u64, u32, u32, &wgpu::Texture)>,
        content_changed: bool,
        overlay: Option<PresentOverlay<'_>>,
    ) -> Result<bool, String> {
        let Some((_, tex_w, tex_h, _)) = screen else {
            return Ok(false);
        };
        let rect = fit_viewport_rect(
            f64::from(self.config.width.max(1)),
            f64::from(self.config.height.max(1)),
            f64::from(tex_w),
            f64::from(tex_h),
        );
        self.present_with_overlay_in(ctx, screen, content_changed, overlay, rect)
    }

    pub fn present_with_overlay_in(
        &mut self,
        ctx: &GpuContext,
        screen: Option<(u64, u32, u32, &wgpu::Texture)>,
        content_changed: bool,
        overlay: Option<PresentOverlay<'_>>,
        rect: ViewportRect,
    ) -> Result<bool, String> {
        if !self.needs_present && !content_changed {
            return Ok(false);
        }
        let Some((id, _, _, texture)) = screen else {
            return Ok(false);
        };
        if self.bound_screen_id != Some(id) {
            self.screen_bind_group = Some(self.make_bind_group(ctx, texture, "window screen bind group"));
            self.bound_screen_id = Some(id);
        }
        let out = self.draw_frame(ctx, self.screen_bind_group.as_ref(), overlay, &rect)?;
        if out {
            self.needs_present = false;
        }
        Ok(out)
    }
}
