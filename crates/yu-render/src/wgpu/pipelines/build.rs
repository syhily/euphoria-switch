mod resources;
use std::collections::BTreeMap;

use resources::PipelineResources;
use yu_diag::Diag;
use yu_gfx::BlendMode;

use crate::wgpu::ScaleFilter;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::blend_state;
use crate::wgpu::pipelines::src_mode;

impl PipelineCache {
    pub fn prewarm(&mut self, ctx: &GpuContext) {
        let mut failures = 0u32;
        macro_rules! warm {
            ($call:expr) => {
                if $call.is_err() {
                    failures += 1;
                }
            };
        }
        warm!(self.ensure_lerp_pipeline(ctx));
        warm!(self.ensure_resample_pipeline(ctx));
        warm!(self.ensure_layer_merge_pipeline(ctx));
        warm!(self.ensure_composite_pipeline(ctx));
        warm!(self.ensure_anchor_transition_pipeline(ctx));
        warm!(self.ensure_transform_pipeline(ctx));
        warm!(self.ensure_scale_pipeline(ctx, ScaleFilter::Sharp));
        warm!(self.ensure_scale_pipeline(ctx, ScaleFilter::Bicubic));
        warm!(self.ensure_paint_pipeline(ctx, false));
        warm!(self.ensure_paint_pipeline(ctx, true));
        for mode in yu_gfx::BlendMode::ALL {
            if src_mode(mode).is_some() && blend_state(mode).is_some() {
                warm!(self.ensure_pipeline_inner(ctx, mode, false));
                warm!(self.ensure_pipeline_inner(ctx, mode, true));
            }
        }
        if failures > 0 {
            log::debug!(
                target : "yu-render",
                "[pipeline] prewarm has {failures} failures (retried on first use with the usual diagnostics)"
            );
        }
    }
    pub fn new(ctx: &GpuContext) -> Result<Self, Diag> {
        let quad_shader = ctx.create_shader_module("yu-backend-wgpu quad", crate::wgpu::shaders::QUAD);
        let PipelineResources {
            bind_group_layout,
            layout,
            paint_shader,
            paint_layout,
            paint_pipeline_layout,
            lerp_shader,
            lerp_layout,
            lerp_pipeline_layout,
            layer_merge_shader,
            layer_merge_layout,
            layer_merge_pipeline_layout,
            composite_shader,
            composite_layout,
            composite_pipeline_layout,
            transform_shader,
            transform_layout,
            transform_pipeline_layout,
            resample_shader,
            resample_layout,
            resample_pipeline_layout,
            transition_anchor_shader,
            transition_anchor_layout,
            transition_anchor_pipeline_layout,
            samplers,
            scale_psb_shader,
            scale_psa_shader,
            scale_layout,
            scale_pipeline_layout,
        } = PipelineResources::build(ctx);
        Ok(Self {
            quad_shader,
            bind_group_layout,
            layout,
            samplers,
            pipelines: BTreeMap::new(),
            bind_groups: crate::wgpu::pipelines::BoundedGroupCache::new(4096),
            param_groups: crate::wgpu::pipelines::ParamGroupCache::default(),
            scale_layout,
            scale_pipeline_layout,
            scale_shaders: [scale_psb_shader, scale_psa_shader],
            scale_pipelines: [None, None],
            scale_groups: crate::wgpu::pipelines::BoundedGroupCache::new(
                crate::wgpu::pipelines::scale::MAX_SCALE_GROUPS,
            ),
            paint_layout,
            paint_pipeline_layout,
            paint_shader,
            paint_pipelines: [None, None],
            lerp_shader,
            lerp_layout,
            lerp_pipeline_layout,
            lerp_pipeline: None,
            layer_merge_shader,
            layer_merge_layout,
            layer_merge_pipeline_layout,
            layer_merge_pipeline: None,
            composite_shader,
            composite_layout,
            composite_pipeline_layout,
            composite_pipeline: None,
            transform_shader,
            transform_layout,
            transform_pipeline_layout,
            transform_pipeline: None,
            resample_shader,
            resample_layout,
            resample_pipeline_layout,
            resample_pipeline: None,
            anchor_transition_shader: transition_anchor_shader,
            anchor_transition_layout: transition_anchor_layout,
            anchor_transition_pipeline_layout: transition_anchor_pipeline_layout,
            anchor_transition_pipeline: None,
            paint_groups: crate::wgpu::pipelines::BoundedGroupCache::new(
                crate::wgpu::pipelines::paint::MAX_PAINT_GROUPS,
            ),
            total_pipelines_created: 0,
            total_bind_groups_created: 0,
        })
    }
    pub(crate) fn ensure_pipeline_inner(
        &mut self,
        ctx: &GpuContext,
        mode: BlendMode,
        opaque_tex: bool,
    ) -> Result<bool, Diag> {
        if self.pipelines.contains_key(&(mode, opaque_tex)) {
            return Ok(true);
        }
        let Some(blend) = blend_state(mode) else {
            return Ok(false);
        };
        let Some(src_mode) = src_mode(mode) else {
            return Ok(false);
        };

        let label = if opaque_tex {
            format!("yu-backend-wgpu group-opaque blend {}", mode.name())
        } else {
            format!("yu-backend-wgpu blend {}", mode.name())
        };
        let src_const = f64::from(src_mode);
        let op_const = if opaque_tex { 1.0 } else { 0.0 };
        let constants = [("SRC_MODE", src_const), ("OPAQUE_TEX", op_const)];
        let pipeline = ctx.checked(code::TARGET, "render pipeline", || {
            crate::wgpu::pipelines::layout::quad_render_pipeline(
                ctx,
                &label,
                &self.layout,
                &self.quad_shader,
                &constants,
                Some(blend),
                wgpu::ColorWrites::ALL,
            )
        })?;
        self.pipelines.insert((mode, opaque_tex), pipeline);
        self.total_pipelines_created += 1;
        Ok(true)
    }
}
