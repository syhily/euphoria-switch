use yu_diag::Diag;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::ParamKind;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::create_group;
use crate::wgpu::pipelines::create_uniform_buffer;
use crate::wgpu::pipelines::layout::fullscreen_pipeline;

impl PipelineCache {
    pub fn ensure_transform_pipeline(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        if self.transform_pipeline.is_some() {
            return Ok(());
        }
        let pipeline = ctx.checked(code::TARGET, "transform pipeline", || {
            fullscreen_pipeline(
                ctx,
                "yu-backend-wgpu transform",
                &self.transform_shader,
                &self.transform_pipeline_layout,
            )
        })?;
        self.transform_pipeline = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub fn transform_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.transform_pipeline.as_ref()
    }

    pub fn create_transform_bind_group(
        &mut self,
        ctx: &GpuContext,
        view: &wgpu::TextureView,
        params: [i32; 4],
        m: [f32; 4],
        texture_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        self.create_transform_bind_group_n(ctx, view, params, m, [0; 4], texture_id)
    }

    pub fn create_transform_bind_group_n(
        &mut self,
        ctx: &GpuContext,
        view: &wgpu::TextureView,
        params: [i32; 4],
        m: [f32; 4],
        n: [u32; 4],
        texture_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let words: [u32; 12] = [
            params[0] as u32,
            params[1] as u32,
            params[2] as u32,
            params[3] as u32,
            m[0].to_bits(),
            m[1].to_bits(),
            m[2].to_bits(),
            m[3].to_bits(),
            n[0],
            n[1],
            n[2],
            n[3],
        ];
        let ids = [texture_id, 0, 0, 0];
        if let Some(hit) = self.param_groups.get(ParamKind::Transform, 0, ids, words) {
            return Ok(hit);
        }
        let buffer = create_uniform_buffer(ctx, "yu-backend-wgpu transform uniform", &words);
        let group = create_group(ctx, &self.transform_layout, &[view], &buffer)?;
        self.param_groups
            .insert(ParamKind::Transform, 0, ids, words, group.clone());
        self.total_bind_groups_created += 1;
        Ok(group)
    }
}
