use crate::core::exact::ExactCarry;
use crate::core::exact::ExactGpuParams;
use crate::core::exact::ExactKernel;
use crate::wgpu::device::GpuContext;
use crate::wgpu::shaders::exact_compose_wgsl;

pub(super) struct Kernels {
    pipelines: [wgpu::ComputePipeline; ExactKernel::ALL.len()],
    carry: ExactCarry,
}

impl Kernels {
    pub(super) fn new(
        ctx: &GpuContext,
        layout: &wgpu::PipelineLayout,
        carry: ExactCarry,
    ) -> Result<Self, yu_diag::Diag> {
        let shader = ctx.create_shader_module("yu-backend-wgpu exact compose", exact_compose_wgsl());
        let mut pipelines = Vec::with_capacity(ExactKernel::ALL.len());
        for kernel in ExactKernel::ALL {
            pipelines.push(ctx.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: Some(kernel.entry()),
                layout: Some(layout),
                module: &shader,
                entry_point: Some(kernel.entry()),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            })?);
        }
        let pipelines = pipelines
            .try_into()
            .map_err(|_| yu_diag::Diag::recoverable(crate::wgpu::device::code::TARGET, yu_diag::Boundary::Platform))?;
        Ok(Self { pipelines, carry })
    }

    pub(super) fn dispatch(&self, pass: &mut wgpu::ComputePass<'_>, p: &ExactGpuParams) -> u64 {
        p.dispatch(self.carry, |kernel, x, y| {
            pass.set_pipeline(&self.pipelines[kernel as usize]);
            pass.dispatch_workgroups(x, y, 1);
        })
    }
}
