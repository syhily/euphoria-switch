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
    pub(crate) fn prewarm(&mut self, ctx: &GpuContext) {
        let mut failures: Vec<String> = Vec::new();
        macro_rules! warm {
            ($name:expr, $call:expr) => {
                if let Err(error) = $call {
                    failures.push(format!("{}: {error}", $name));
                }
            };
        }
        warm!("lerp", self.ensure_lerp_pipeline(ctx));
        warm!("resample", self.ensure_resample_pipeline(ctx));
        warm!("layer merge", self.ensure_layer_merge_pipeline(ctx));
        warm!("composite", self.ensure_composite_pipeline(ctx));
        warm!("anchor transition", self.ensure_anchor_transition_pipeline(ctx));
        warm!("transform", self.ensure_transform_pipeline(ctx));
        warm!("scale sharp", self.ensure_scale_pipeline(ctx, ScaleFilter::Sharp));
        warm!("scale bicubic", self.ensure_scale_pipeline(ctx, ScaleFilter::Bicubic));
        warm!("paint rgba", self.ensure_paint_pipeline(ctx, false));
        warm!("paint alpha", self.ensure_paint_pipeline(ctx, true));
        warm!("constant blend", self.ensure_constant_pipeline(ctx));
        warm!("glyph over", self.ensure_glyph_pipelines(ctx));
        let mut seen = std::collections::BTreeSet::new();
        for mode in yu_gfx::BlendMode::ALL {
            for pixel_alpha in [false, true] {
                let sm = src_mode(mode, pixel_alpha);
                if !seen.insert((sm, format!("{:?}", blend_state(mode, pixel_alpha)))) {
                    continue;
                }
                warm!(
                    format!("blend {mode:?} pixel_alpha={pixel_alpha}"),
                    self.ensure_pipeline_inner(ctx, mode, pixel_alpha)
                );
            }
        }
        if !failures.is_empty() {
            let detail = format!(
                "pipeline prewarm failed for {} pipeline(s):\n{}",
                failures.len(),
                failures.join("\n")
            );
            log::error!(target: "yu-render", "[pipeline] {detail}");
            if let Some(error_file) = &ctx.error_file {
                if let Some(parent) = error_file.parent() {
                    let _ = std::fs::create_dir_all(parent);
                }
                let _ = std::fs::write(error_file, &detail);
            }
        }
    }
    pub fn new(ctx: &GpuContext) -> Result<Self, Diag> {
        let quad_shader = ctx.create_shader_module("yu-backend-wgpu quad", crate::wgpu::shaders::QUAD);
        let glyph_mask_shader = ctx.create_shader_module("yu-backend-wgpu glyph mask", yu_shader::shaders::GLYPH_MASK);
        let PipelineResources {
            bind_group_layout,
            layout,
            glyph_mask_tint_layout,
            glyph_mask_pipeline_layout,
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
            constant_pipeline: None,
            glyph_over_pipeline: None,
            glyph_replace_pipeline: None,
            glyph_mask_shader,
            glyph_mask_pipeline_layout,
            glyph_mask_tint_layout,
            glyph_mask_over_pipeline: None,
            glyph_mask_replace_pipeline: None,
            tint_bind_groups: BTreeMap::new(),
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
    pub(crate) fn ensure_glyph_pipelines_inner(&mut self, ctx: &GpuContext) -> Result<bool, Diag> {
        if self.glyph_over_pipeline.is_none() {
            self.glyph_over_pipeline = Some(Self::glyph_pipeline(
                ctx,
                &self.layout,
                &self.quad_shader,
                "yu-backend-wgpu glyph over",
                crate::wgpu::pipelines::glyph_over_blend_state(),
            )?);
            self.total_pipelines_created += 1;
        }
        if self.glyph_replace_pipeline.is_none() {
            self.glyph_replace_pipeline = Some(Self::glyph_pipeline(
                ctx,
                &self.layout,
                &self.quad_shader,
                "yu-backend-wgpu glyph replace",
                wgpu::BlendState::REPLACE,
            )?);
            self.total_pipelines_created += 1;
        }
        if self.glyph_mask_over_pipeline.is_none() {
            self.glyph_mask_over_pipeline = Some(self.mask_pipeline(
                ctx,
                "yu-backend-wgpu glyph mask over",
                crate::wgpu::pipelines::glyph_over_blend_state(),
            )?);
            self.total_pipelines_created += 1;
        }
        if self.glyph_mask_replace_pipeline.is_none() {
            self.glyph_mask_replace_pipeline =
                Some(self.mask_pipeline(ctx, "yu-backend-wgpu glyph mask replace", wgpu::BlendState::REPLACE)?);
            self.total_pipelines_created += 1;
        }
        Ok(true)
    }

    fn mask_pipeline(
        &self,
        ctx: &GpuContext,
        label: &str,
        blend: wgpu::BlendState,
    ) -> Result<wgpu::RenderPipeline, Diag> {
        ctx.checked(code::TARGET, "render pipeline", || {
            crate::wgpu::pipelines::layout::quad_render_pipeline(
                ctx,
                label,
                &self.glyph_mask_pipeline_layout,
                &self.glyph_mask_shader,
                &[],
                Some(blend),
                wgpu::ColorWrites::ALL,
            )
        })?
    }

    fn glyph_pipeline(
        ctx: &GpuContext,
        layout: &wgpu::PipelineLayout,
        shader: &wgpu::ShaderModule,
        label: &str,
        blend: wgpu::BlendState,
    ) -> Result<wgpu::RenderPipeline, Diag> {
        let constants = [("SRC_MODE", f64::from(crate::wgpu::pipelines::GLYPH_SRC_MODE))];
        ctx.checked(code::TARGET, "render pipeline", || {
            crate::wgpu::pipelines::layout::quad_render_pipeline(
                ctx,
                label,
                layout,
                shader,
                &constants,
                Some(blend),
                wgpu::ColorWrites::ALL,
            )
        })?
    }

    pub(crate) fn ensure_constant_pipeline_inner(&mut self, ctx: &GpuContext) -> Result<bool, Diag> {
        if self.constant_pipeline.is_some() {
            return Ok(true);
        }
        let label = "yu-backend-wgpu blend constant layer alpha";
        let constants = [("SRC_MODE", f64::from(crate::wgpu::pipelines::CONSTANT_SRC_MODE))];
        let pipeline = ctx.checked(code::TARGET, "render pipeline", || {
            crate::wgpu::pipelines::layout::quad_render_pipeline(
                ctx,
                label,
                &self.layout,
                &self.quad_shader,
                &constants,
                Some(crate::wgpu::pipelines::constant_blend_state()),
                wgpu::ColorWrites::ALL,
            )
        })??;
        self.constant_pipeline = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(true)
    }

    pub(crate) fn ensure_pipeline_inner(
        &mut self,
        ctx: &GpuContext,
        mode: BlendMode,
        pixel_alpha: bool,
    ) -> Result<bool, Diag> {
        let (key_mode, key_pa) = crate::wgpu::pipelines::quad_blend_key(mode, pixel_alpha);
        if self.pipelines.contains_key(&(key_mode, key_pa, false)) {
            return Ok(true);
        }
        let blend = blend_state(mode, pixel_alpha);
        let src_mode = src_mode(mode, pixel_alpha);
        let label = format!("yu-backend-wgpu blend {} pixel_alpha={pixel_alpha}", mode.name());
        let src_const = f64::from(src_mode);
        let constants = [("SRC_MODE", src_const)];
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
        })??;
        self.pipelines.insert((key_mode, key_pa, false), pipeline);
        self.total_pipelines_created += 1;
        Ok(true)
    }
}
