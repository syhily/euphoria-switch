use yu_diag::Diag;
use yu_shader::plan::Program;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::PipelineCache;

pub(super) const MAX_PAINT_GROUPS: usize = 512;

impl PipelineCache {
    pub(crate) fn ensure_paint_bind_group(
        &mut self,
        ctx: &GpuContext,
        alpha_only: bool,
        color: [f32; 4],
    ) -> Result<(), Diag> {
        let key = (alpha_only, color.map(f32::to_bits));
        if self.paint_groups.contains_key(&key) {
            return Ok(());
        }
        let uniform = wgpu::util::DeviceExt::create_buffer_init(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu paint color"),
                contents: bytemuck::cast_slice(&color),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let layout = self.group_layout(Program::Paint, 0)?;
        let group = ctx.checked(code::BIND_GROUP, "fill bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu paint bind group"),
                layout,
                entries: &[wgpu::BindGroupEntry {
                    binding: 0,
                    resource: uniform.as_entire_binding(),
                }],
            })
        })?;
        self.paint_groups.insert(key, group);
        self.total_bind_groups_created += 1;
        Ok(())
    }

    pub(crate) fn paint_bind_group(&self, alpha_only: bool, color: [u32; 4]) -> Option<&wgpu::BindGroup> {
        self.paint_groups.get(&(alpha_only, color))
    }
}
