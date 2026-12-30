use yu_diag::Diag;
use yu_shader::plan::Program;

use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::PipelineCache;

impl PipelineCache {
    pub(crate) fn create_lerp_bind_group(
        &mut self,
        ctx: &GpuContext,
        from: &wgpu::TextureView,
        to: &wgpu::TextureView,
        dims: (u32, u32),
        ids: [u64; 2],
    ) -> Result<wgpu::BindGroup, Diag> {
        let (frame, output_width) = dims;
        let mut words = [0u32; 12];
        words[0] = frame;
        words[1] = output_width;
        self.create_param_group(ctx, Program::Lerp, [ids[0], ids[1], 0, 0], words, &[from, to])
    }
}
