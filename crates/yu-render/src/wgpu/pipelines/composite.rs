use yu_diag::Diag;
use yu_shader::plan::Program;

use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::PipelineCache;

pub(crate) struct LayerMergeBindParams {
    pub src_layer_alpha: u32,
    pub dst_layer_alpha: u32,
    pub origin: (u32, u32),
    pub dx: i32,
    pub dy: i32,
}

pub(crate) struct CompositeBindParams {
    pub mode: u32,
    pub src_layer_alpha: u32,
    pub dst_layer_alpha: u32,
    pub dx: i32,
    pub dy: i32,
}

pub(crate) struct AnchorTransitionParams {
    pub tex_ids: [u64; 4],
    pub mode: u32,
    pub dx: i32,
    pub dy: i32,
    pub set: i32,
    pub set2: i32,
}

impl PipelineCache {
    pub(crate) fn create_anchor_transition_bind_group(
        &mut self,
        ctx: &GpuContext,
        base: &wgpu::TextureView,
        from: &wgpu::TextureView,
        to: &wgpu::TextureView,
        mask: &wgpu::TextureView,
        params: AnchorTransitionParams,
    ) -> Result<wgpu::BindGroup, Diag> {
        let AnchorTransitionParams {
            tex_ids,
            mode,
            dx,
            dy,
            set,
            set2,
        } = params;
        let uniform = [
            mode,
            dx as u32,
            dy as u32,
            set.clamp(0, 256) as u32,
            set2.clamp(0, 256) as u32,
            0,
            0,
            0,
        ];
        let mut words = [0u32; 12];
        words[..8].copy_from_slice(&uniform);
        self.create_param_group(ctx, Program::Transition, tex_ids, words, &[base, from, to, mask])
    }

    pub(crate) fn create_composite_bind_group(
        &mut self,
        ctx: &GpuContext,
        lower: &wgpu::TextureView,
        upper: &wgpu::TextureView,
        params: CompositeBindParams,
        lower_id: u64,
        upper_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let CompositeBindParams {
            mode,
            src_layer_alpha,
            dst_layer_alpha,
            dx,
            dy,
        } = params;
        let uniform = [mode, src_layer_alpha, dst_layer_alpha, dx as u32, dy as u32, 0, 0, 0];
        let mut words = [0u32; 12];
        words[..8].copy_from_slice(&uniform);
        self.create_param_group(
            ctx,
            Program::Composite,
            [lower_id, upper_id, 0, 0],
            words,
            &[lower, upper],
        )
    }

    pub(crate) fn create_layer_merge_bind_group(
        &mut self,
        ctx: &GpuContext,
        lower: &wgpu::TextureView,
        upper: &wgpu::TextureView,
        params: LayerMergeBindParams,
        lower_id: u64,
        upper_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let LayerMergeBindParams {
            src_layer_alpha,
            dst_layer_alpha,
            origin,
            dx,
            dy,
        } = params;
        let uniform = [
            src_layer_alpha,
            dst_layer_alpha,
            dx as u32,
            dy as u32,
            origin.0,
            origin.1,
            0,
            0,
        ];
        let mut words = [0u32; 12];
        words[..8].copy_from_slice(&uniform);
        self.create_param_group(ctx, Program::Merge, [lower_id, upper_id, 0, 0], words, &[lower, upper])
    }
}
