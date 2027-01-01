use yu_diag::Diag;
use yu_shader::plan::Program;
use yu_shader::plan::program_spec;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::GroupRef;
use crate::wgpu::pipelines::PipelineCache;

impl PipelineCache {
    pub(crate) fn create_param_group(
        &mut self,
        ctx: &GpuContext,
        program: Program,
        ids: [u64; 4],
        words: [u32; 12],
        views: &[&wgpu::TextureView],
    ) -> Result<wgpu::BindGroup, Diag> {
        if let Some(hit) = self.param_groups.get_cloned(&(program, ids, words)) {
            return Ok(hit);
        }
        let label = format!("yu-backend-wgpu {} params", program_spec(program).name);
        let buffer = create_uniform_buffer(ctx, &label, &words);
        let group = create_group(ctx, self.group_layout(program, 0)?, views, &buffer)?;
        let key = (program, ids, words);
        let evicted = self.param_groups.insert(key, group.clone());
        self.index_group(ids, GroupRef::Param(key));
        self.forget_evicted(evicted.into_iter().map(GroupRef::Param));
        self.total_bind_groups_created += 1;
        Ok(group)
    }
}

fn create_uniform_buffer(ctx: &GpuContext, label: &str, words: &[u32]) -> wgpu::Buffer {
    wgpu::util::DeviceExt::create_buffer_init(
        &ctx.device,
        &wgpu::util::BufferInitDescriptor {
            label: Some(label),
            contents: bytemuck::cast_slice(words),
            usage: wgpu::BufferUsages::UNIFORM,
        },
    )
}

fn create_group(
    ctx: &GpuContext,
    layout: &wgpu::BindGroupLayout,
    views: &[&wgpu::TextureView],
    buffer: &wgpu::Buffer,
) -> Result<wgpu::BindGroup, Diag> {
    let mut entries: Vec<wgpu::BindGroupEntry<'_>> = Vec::with_capacity(views.len() + 1);
    for (index, view) in views.iter().enumerate() {
        entries.push(wgpu::BindGroupEntry {
            binding: index as u32,
            resource: wgpu::BindingResource::TextureView(view),
        });
    }
    entries.push(wgpu::BindGroupEntry {
        binding: views.len() as u32,
        resource: buffer.as_entire_binding(),
    });
    ctx.checked(code::BIND_GROUP, "param bind group", || {
        ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("yu-backend-wgpu cached param bind group"),
            layout,
            entries: &entries,
        })
    })
}
