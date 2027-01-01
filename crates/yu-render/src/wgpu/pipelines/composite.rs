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

impl PipelineCache {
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

pub(crate) struct LerpBindParams {
    pub tex_ids: [u64; 2],
    pub f: u32,
    pub output_width: u32,
}

pub(crate) struct AnchorTransitionBindParams {
    pub tex_ids: [u64; 4],
    pub mode: u32,
    pub dx: i32,
    pub dy: i32,
    pub progress: i32,
    pub contrast: i32,
}

impl PipelineCache {
    pub(crate) fn create_lerp_bind_group(
        &mut self,
        ctx: &GpuContext,
        views: [&wgpu::TextureView; 2],
        params: LerpBindParams,
    ) -> Result<wgpu::BindGroup, Diag> {
        let LerpBindParams {
            tex_ids,
            f,
            output_width,
        } = params;
        let mut words = [0u32; 12];
        words[0] = f;
        words[1] = output_width;
        self.create_param_group(ctx, Program::Lerp, [tex_ids[0], tex_ids[1], 0, 0], words, &views)
    }

    pub(crate) fn create_anchor_transition_bind_group(
        &mut self,
        ctx: &GpuContext,
        views: [&wgpu::TextureView; 4],
        params: AnchorTransitionBindParams,
    ) -> Result<wgpu::BindGroup, Diag> {
        let AnchorTransitionBindParams {
            tex_ids,
            mode,
            dx,
            dy,
            progress,
            contrast,
        } = params;
        let mut words = [0u32; 12];
        words[0] = mode;
        words[1] = dx as u32;
        words[2] = dy as u32;
        words[3] = progress as u32;
        words[4] = contrast as u32;
        self.create_param_group(ctx, Program::Transition, tex_ids, words, &views)
    }
}
