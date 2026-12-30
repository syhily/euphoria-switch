use yu_shader::plan::ProgramSpec;

use crate::wgpu::device::GpuContext;

pub(super) struct ProgramResources {
    pub shader: wgpu::ShaderModule,
    pub group_layouts: Vec<wgpu::BindGroupLayout>,
    pub layout: wgpu::PipelineLayout,
}

impl ProgramResources {
    pub(super) fn build(ctx: &GpuContext, spec: &ProgramSpec) -> Self {
        let name = format!("yu-backend-wgpu {}", spec.name);
        let shader = ctx.create_program_shader_module(spec.program);
        let group_layouts: Vec<wgpu::BindGroupLayout> = (spec.groups)()
            .into_iter()
            .enumerate()
            .map(|(index, entries)| {
                ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                    label: Some(&format!("{name} bind group {index}")),
                    entries: &entries,
                })
            })
            .collect();
        let bind_group_layouts: Vec<Option<&wgpu::BindGroupLayout>> = group_layouts.iter().map(Some).collect();
        let layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some(&format!("{name} pipeline layout")),
            bind_group_layouts: &bind_group_layouts,
            immediate_size: 0,
        });
        Self {
            shader,
            group_layouts,
            layout,
        }
    }
}
