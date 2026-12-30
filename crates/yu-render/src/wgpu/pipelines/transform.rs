use yu_diag::Diag;
use yu_shader::plan::Program;

use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::PipelineCache;

impl PipelineCache {
    pub(crate) fn create_transform_bind_group(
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
        self.create_param_group(ctx, Program::Transform, [texture_id, 0, 0, 0], words, &[view])
    }
}
