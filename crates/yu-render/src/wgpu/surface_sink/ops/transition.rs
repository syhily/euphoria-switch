use std::rc::Rc;

use yu_diag::Boundary;
use yu_diag::Diag;
use yu_gfx::FrozenSurface;
use yu_gfx::surface::Texture;
use yu_gfx::surface::session::GpuSurface;
use yu_shader::plan::Program;

use crate::wgpu::pipelines::AnchorTransitionBindParams;
use crate::wgpu::pipelines::LerpBindParams;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::surface_sink::shared::SinkShared;

pub(crate) struct TransitionArgs {
    pub(crate) masked: bool,
    pub(crate) anchored: bool,
    pub(crate) dx: i64,
    pub(crate) dy: i64,
    pub(crate) blend: i64,
    pub(crate) blend2: i64,
}

pub(crate) struct TransitionRequest<'a> {
    pub(crate) base: &'a Rc<FrozenSurface>,
    pub(crate) base_pixels: Option<&'a Texture>,
    pub(crate) from: &'a Rc<FrozenSurface>,
    pub(crate) from_pixels: Option<&'a Texture>,
    pub(crate) to: &'a Rc<FrozenSurface>,
    pub(crate) to_pixels: Option<&'a Texture>,
    pub(crate) mask: Option<(&'a Rc<FrozenSurface>, Option<&'a Texture>)>,
    pub(crate) anchored: bool,
    pub(crate) dx: i64,
    pub(crate) dy: i64,
    pub(crate) blend: i64,
    pub(crate) blend2: i64,
}

impl SinkShared {
    pub(crate) fn transition(&mut self, request: TransitionRequest<'_>) -> Result<GpuSurface, Diag> {
        let TransitionRequest {
            base,
            base_pixels,
            from,
            from_pixels,
            to,
            to_pixels,
            mask,
            anchored,
            dx,
            dy,
            blend,
            blend2,
        } = request;
        let canvas = base.canvas();
        if canvas.width == 0 || canvas.height == 0 {
            return Err(Diag::recoverable("gpu.surface_sink.zero_size", Boundary::Platform)
                .with_detail("a zero-size transition keeps the cpu kernel"));
        }
        let base_tex = self.any_input_texture(base, base_pixels)?;
        let from_tex = self.any_input_texture(from, from_pixels)?;
        let to_tex = self.any_input_texture(to, to_pixels)?;
        let (dx, dy) = (
            i32::try_from(dx).map_err(|_| {
                Diag::recoverable("gpu.surface_sink.transition", Boundary::Platform).with_detail("dx overflows i32")
            })?,
            i32::try_from(dy).map_err(|_| {
                Diag::recoverable("gpu.surface_sink.transition", Boundary::Platform).with_detail("dy overflows i32")
            })?,
        );
        let out = if anchored {
            let mask_tex = match mask {
                Some((surface, pixels)) => self.any_input_texture(surface, pixels)?,
                None => Rc::clone(&to_tex),
            };
            self.pipelines
                .ensure_render(&self.ctx, RenderKey::Program(Program::Transition))?;
            let bind = self.pipelines.create_anchor_transition_bind_group(
                &self.ctx,
                [&base_tex.view, &from_tex.view, &to_tex.view, &mask_tex.view],
                AnchorTransitionBindParams {
                    tex_ids: [base_tex.id, from_tex.id, to_tex.id, mask_tex.id],
                    mode: u32::from(mask.is_some()),
                    dx,
                    dy,
                    progress: i32::try_from(blend.clamp(-1, 1_000_000)).unwrap_or(i32::MAX),
                    contrast: i32::try_from(blend2.clamp(-1, 1_000_000)).unwrap_or(i32::MAX),
                },
            )?;
            let out = self.acquire(canvas.width, canvas.height, "surface sink transition")?;
            self.draw_fullscreen(&out, Program::Transition, &bind)?;
            out
        } else {
            let f = (blend.clamp(0, 255) as u32) + 1;
            if (f >= 256 || from_tex.id == to_tex.id) && to_tex.width == canvas.width && to_tex.height == canvas.height
            {
                let surface = self.gpu_output(&to_tex, canvas, base.size());
                self.stats.executed = self.stats.executed.saturating_add(1);
                return Ok(GpuSurface {
                    surface,
                    alpha_aware: Some(true),
                });
            }
            self.pipelines
                .ensure_render(&self.ctx, RenderKey::Program(Program::Lerp))?;
            let bind = self.pipelines.create_lerp_bind_group(
                &self.ctx,
                [&from_tex.view, &to_tex.view],
                LerpBindParams {
                    tex_ids: [from_tex.id, to_tex.id],
                    f,
                    output_width: canvas.width,
                },
            )?;
            let out = self.acquire(canvas.width, canvas.height, "surface sink transition")?;
            self.draw_fullscreen(&out, Program::Lerp, &bind)?;
            out
        };
        self.stats.executed = self.stats.executed.saturating_add(1);
        let surface = self.gpu_output(&out, canvas, base.size());
        self.stage_output(&surface, out);
        Ok(GpuSurface {
            surface,
            alpha_aware: Some(true),
        })
    }
}
