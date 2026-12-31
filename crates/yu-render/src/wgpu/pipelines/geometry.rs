use yu_diag::Diag;
use yu_shader::plan::Program;

use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::PipelineCache;

pub(crate) struct Size4Params {
    pub mode: u32,
    pub ratio: i32,
    pub left: i32,
    pub top: i32,

    pub dst_w: i32,
    pub dst_h: i32,
    pub region_w: i32,
    pub region_h: i32,
}

impl PipelineCache {
    pub(crate) fn create_size4_bind_group(
        &mut self,
        ctx: &GpuContext,
        view: &wgpu::TextureView,
        params: &Size4Params,
        texture_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let words = [
            params.mode,
            params.ratio as u32,
            params.left as u32,
            params.top as u32,
            params.dst_w as u32,
            params.dst_h as u32,
            params.region_w as u32,
            params.region_h as u32,
            0,
            0,
            0,
            0,
        ];
        self.create_param_group(ctx, Program::Size4, [texture_id, 0, 0, 0], words, &[view])
    }

    pub(crate) fn create_rotate_bind_group(
        &mut self,
        ctx: &GpuContext,
        view: &wgpu::TextureView,
        fixed: &yu_gfx::surface::rotation::RotationFixed,
        texture_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let words = [
            fixed.mode,
            fixed.lt180,
            fixed.w as u32,
            fixed.h as u32,
            fixed.s as u32,
            fixed.c as u32,
            fixed.base_x as u32,
            fixed.base_y as u32,
            fixed.p0x as u32,
            fixed.p0y as u32,
            fixed.p1x as u32,
            fixed.p1y as u32,
        ];
        self.create_param_group(ctx, Program::Rotate, [texture_id, 0, 0, 0], words, &[view])
    }
}
