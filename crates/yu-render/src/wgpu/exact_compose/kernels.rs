use crate::core::exact::ExactGpuParams;
use crate::core::exact::ExactKernel;
use crate::wgpu::device::GpuContext;
use crate::wgpu::shaders::exact_compose_wgsl;

pub(super) struct Kernels([wgpu::ComputePipeline; ExactKernel::ALL.len()]);

impl Kernels {
    pub(super) fn new(ctx: &GpuContext, layout: &wgpu::PipelineLayout) -> Self {
        let shader = ctx.create_shader_module("yu-backend-wgpu exact compose", exact_compose_wgsl());
        Self(ExactKernel::ALL.map(|kernel| {
            ctx.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(kernel.entry()),
                layout: Some(layout),
                module: &shader,
                entry_point: Some(kernel.entry()),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })
        }))
    }

    pub(super) fn dispatch(&self, pass: &mut wgpu::ComputePass<'_>, p: &ExactGpuParams) -> u64 {
        p.dispatch(|kernel, x, y| {
            pass.set_pipeline(&self.0[kernel as usize]);
            pass.dispatch_workgroups(x, y, 1);
        })
    }
}
