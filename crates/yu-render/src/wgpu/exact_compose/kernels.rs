use naga::ShaderStage;
use yu_diag::Boundary;
use yu_diag::Diag;
use yu_shader::plan;
use yu_shader::plan::Program;

use crate::core::exact::ExactCarry;
use crate::core::exact::ExactGpuParams;
use crate::core::exact::ExactKernel;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::ProgramModules;
use crate::wgpu::device::code;

pub(super) struct Kernels {
    pipelines: [wgpu::ComputePipeline; ExactKernel::ALL.len()],
    carry: ExactCarry,
}

impl Kernels {
    pub(super) fn new(ctx: &GpuContext, layout: &wgpu::PipelineLayout, carry: ExactCarry) -> Result<Self, Diag> {
        let modules = ctx.create_program_shader_module(Program::ExactCompose);
        let mut pipelines = Vec::with_capacity(ExactKernel::ALL.len());
        for kernel in ExactKernel::ALL {
            pipelines.push(Self::pipeline(ctx, layout, &modules, kernel)?);
        }
        let pipelines = pipelines
            .try_into()
            .map_err(|_| Diag::recoverable(code::PIPELINE, Boundary::Platform))?;
        Ok(Self { pipelines, carry })
    }

    fn pipeline(
        ctx: &GpuContext,
        layout: &wgpu::PipelineLayout,
        modules: &ProgramModules,
        kernel: ExactKernel,
    ) -> Result<wgpu::ComputePipeline, Diag> {
        let variant = plan::stage(Program::ExactCompose, ShaderStage::Compute, kernel.entry(), &[]);
        let Some(module) = variant.and_then(|variant| modules.precompiled(variant)) else {
            let descriptor = Self::descriptor(layout, kernel, &modules.base);
            return ctx.create_compute_pipeline(&descriptor);
        };
        let descriptor = Self::descriptor(layout, kernel, module);
        match ctx.create_compute_pipeline(&descriptor) {
            Ok(pipeline) => Ok(pipeline),
            Err(first) => {
                let descriptor = Self::descriptor(layout, kernel, &modules.base);
                ctx.retry_without_precompiled(kernel.entry(), first, || {
                    ctx.create_compute_pipeline_fallback(&descriptor)
                })
            }
        }
    }

    fn descriptor<'a>(
        layout: &'a wgpu::PipelineLayout,
        kernel: ExactKernel,
        module: &'a wgpu::ShaderModule,
    ) -> wgpu::ComputePipelineDescriptor<'a> {
        wgpu::ComputePipelineDescriptor {
            label: Some(kernel.entry()),
            layout: Some(layout),
            module,
            entry_point: Some(kernel.entry()),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        }
    }

    pub(super) fn dispatch(&self, pass: &mut wgpu::ComputePass<'_>, p: &ExactGpuParams) -> u64 {
        p.dispatch(self.carry, |kernel, x, y| {
            pass.set_pipeline(&self.pipelines[kernel as usize]);
            pass.dispatch_workgroups(x, y, 1);
        })
    }
}
