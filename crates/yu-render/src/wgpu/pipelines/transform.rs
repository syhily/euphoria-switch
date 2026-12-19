use yu_diag::Diag;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::PipelineCache;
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
    ) -> Result<wgpu::BindGroup, Diag> {
        self.create_transform_bind_group_n(ctx, view, params, m, [0; 4])
    }

    pub fn create_transform_bind_group_n(
        &mut self,
        ctx: &GpuContext,
        view: &wgpu::TextureView,
        params: [i32; 4],
        m: [f32; 4],
        n: [u32; 4],
    ) -> Result<wgpu::BindGroup, Diag> {
        #[repr(C)]
        #[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
        struct Uniform {
            mode: u32,
            set: i32,
            set2: i32,
            pad: u32,
            m: [f32; 4],
            n: [u32; 4],
        }
        let uniform = [Uniform {
            mode: params[0] as u32,
            set: params[1],
            set2: params[2],
            pad: params[3] as u32,
            m,
            n,
        }];
        let buffer = wgpu::util::DeviceExt::create_buffer_init(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu transform uniform"),
                contents: bytemuck::cast_slice(&uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let group = ctx.checked(code::TARGET, "transform bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu transform bind group"),
                layout: &self.transform_layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            })
        })?;
        self.total_bind_groups_created += 1;
        Ok(group)
    }
}
