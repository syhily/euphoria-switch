use yu_diag::Diag;
use yu_shader::plan::Program;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::PipelineCache;

pub struct ResampleBindGroupRequest<'a> {
    pub view: &'a wgpu::TextureView,

    pub region: (i64, i64, i64, i64),

    pub dst: (u32, u32),

    pub bilinear: bool,

    pub map_mode: u32,

    pub map: wgpu::BindingResource<'a>,
}

impl PipelineCache {
    pub(crate) fn create_resample_bind_group(
        &mut self,
        ctx: &GpuContext,
        req: ResampleBindGroupRequest<'_>,
    ) -> Result<wgpu::BindGroup, Diag> {
        let ResampleBindGroupRequest {
            view,
            region,
            dst,
            bilinear,
            map_mode,
            map,
        } = req;
        let uniform = [
            region.0 as i32,
            region.1 as i32,
            (region.2 - region.0 + 1) as i32,
            (region.3 - region.1 + 1) as i32,
            dst.0 as i32,
            dst.1 as i32,
            i32::from(bilinear),
            0i32,
            map_mode as i32,
            0i32,
            0i32,
            0i32,
        ];
        let buffer = wgpu::util::DeviceExt::create_buffer_init(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu resample uniform"),
                contents: bytemuck::cast_slice(&uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let layout = self.group_layout(Program::Resample, 0)?;
        let group = ctx.checked(code::BIND_GROUP, "resample bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu resample bind group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: buffer.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: map,
                    },
                ],
            })
        })?;
        self.total_bind_groups_created += 1;
        Ok(group)
    }
}
