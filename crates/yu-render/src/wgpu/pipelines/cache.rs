use yu_diag::Diag;
use yu_gfx::BlendMode;

use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::PipelineCache;

impl PipelineCache {
    pub fn pipelines(&self) -> usize {
        self.pipelines.len()
    }

    pub fn pipeline(&self, mode: BlendMode, opaque_tex: bool) -> Option<&wgpu::RenderPipeline> {
        self.pipelines.get(&(mode, opaque_tex))
    }

    pub fn bind_group(&self, texture_id: u64, filter: FilterKind) -> Option<&wgpu::BindGroup> {
        self.bind_groups.get(&(texture_id, filter))
    }

    pub fn normal_pixel_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.normal_pixel_pipeline.as_ref()
    }

    pub fn ensure_normal_pixel_pipeline(&mut self, ctx: &GpuContext) -> Result<bool, Diag> {
        self.ensure_pipeline_inner(ctx, BlendMode::Normal, false, Some(3))
    }

    pub fn ensure_pipeline(&mut self, ctx: &GpuContext, mode: BlendMode, opaque_tex: bool) -> Result<bool, Diag> {
        self.ensure_pipeline_inner(ctx, mode, opaque_tex, None)
    }

    pub fn forget_texture(&mut self, texture_id: u64) {
        self.param_groups.forget_texture(texture_id);
        self.bind_groups.retain(|(id, _), _| *id != texture_id);
        self.scale_groups.retain(|(id, _, _), _| *id != texture_id);
    }

    pub fn retain_textures(&mut self, live: &std::collections::BTreeSet<u64>) {
        self.param_groups.retain_textures(live);
        self.bind_groups.retain(|(id, _), _| live.contains(id));
        self.scale_groups.retain(|(id, _, _), _| live.contains(id));
    }

    pub fn bind_group_count(&self) -> usize {
        self.bind_groups.len()
    }

    pub fn clear_runtime_groups(&mut self) {
        self.param_groups.clear();
        self.bind_groups.clear();
        self.scale_groups.clear();
        self.paint_groups.clear();
    }
}
