use yu_diag::Diag;
use yu_gfx::BlendMode;

use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::PipelineCache;

impl PipelineCache {
    pub(crate) fn pipelines(&self) -> usize {
        self.pipelines.len()
            + usize::from(self.constant_pipeline.is_some())
            + usize::from(self.glyph_over_pipeline.is_some())
            + usize::from(self.glyph_replace_pipeline.is_some())
            + usize::from(self.glyph_mask_over_pipeline.is_some())
            + usize::from(self.glyph_mask_replace_pipeline.is_some())
    }

    pub(crate) fn pipeline(&self, mode: BlendMode, pixel_alpha: bool) -> Option<&wgpu::RenderPipeline> {
        let (mode, pixel_alpha) = crate::wgpu::pipelines::quad_blend_key(mode, pixel_alpha);
        self.pipelines.get(&(mode, pixel_alpha, false))
    }

    pub(crate) fn bind_group(&self, texture_id: u64, filter: FilterKind) -> Option<&wgpu::BindGroup> {
        self.bind_groups.get(&(texture_id, filter))
    }

    pub(crate) fn ensure_pipeline(
        &mut self,
        ctx: &GpuContext,
        mode: BlendMode,
        pixel_alpha: bool,
    ) -> Result<bool, Diag> {
        self.ensure_pipeline_inner(ctx, mode, pixel_alpha)
    }

    pub(crate) fn ensure_constant_pipeline(&mut self, ctx: &GpuContext) -> Result<bool, Diag> {
        self.ensure_constant_pipeline_inner(ctx)
    }

    pub(crate) fn ensure_glyph_pipelines(&mut self, ctx: &GpuContext) -> Result<bool, Diag> {
        self.ensure_glyph_pipelines_inner(ctx)
    }

    pub(crate) fn forget_texture(&mut self, texture_id: u64) {
        self.param_groups.forget_texture(texture_id);
        self.bind_groups.retain(|(id, _), _| *id != texture_id);
        self.scale_groups.retain(|(id, _, _), _| *id != texture_id);
    }

    pub(crate) fn retain_textures(&mut self, live: &std::collections::BTreeSet<u64>) {
        self.param_groups.retain_textures(live);
        self.bind_groups.retain(|(id, _), _| live.contains(id));
        self.scale_groups.retain(|(id, _, _), _| live.contains(id));
    }

    pub(crate) fn bind_group_count(&self) -> usize {
        self.bind_groups.len()
    }

    pub(crate) fn clear_runtime_groups(&mut self) {
        self.param_groups.clear();
        self.bind_groups.clear();
        self.scale_groups.clear();
        self.paint_groups.clear();
    }
}
