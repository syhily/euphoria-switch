use yu_diag::Diag;
use yu_shader::plan::Program;

use crate::wgpu::device::BIND_GROUP;
use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::GroupRef;
use crate::wgpu::pipelines::PipelineCache;

impl PipelineCache {
    pub(crate) fn bind_group(&self, texture_id: u64, filter: FilterKind) -> Option<&wgpu::BindGroup> {
        self.bind_groups.get(&(texture_id, filter))
    }

    pub(crate) fn ensure_bind_group(
        &mut self,
        ctx: &GpuContext,
        texture_id: u64,
        view: &wgpu::TextureView,
        filter: FilterKind,
    ) -> Result<(), Diag> {
        let key = (texture_id, filter);
        if self.bind_groups.contains_key(&key) {
            return Ok(());
        }
        let layout = self.group_layout(Program::Quad, 0)?;
        let bind_group = ctx.checked(BIND_GROUP, "bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu bind group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[filter as usize]),
                    },
                ],
            })
        })?;
        let evicted = self.bind_groups.insert(key, bind_group);
        self.index_group([key.0], GroupRef::Bind(key.0, key.1));
        self.forget_evicted(
            evicted
                .into_iter()
                .map(|(texture, filter)| GroupRef::Bind(texture, filter)),
        );
        self.total_bind_groups_created += 1;
        Ok(())
    }

    pub(crate) fn tint_bind_group(&self, tint: [u8; 3]) -> Option<&wgpu::BindGroup> {
        self.tint_bind_groups.get(&tint)
    }

    pub(crate) fn ensure_tint_bind_group(&mut self, ctx: &GpuContext, tint: [u8; 3]) -> Result<(), Diag> {
        if self.tint_bind_groups.contains_key(&tint) {
            return Ok(());
        }
        let [r, g, b] = tint;
        let data = [f32::from(r) / 255.0, f32::from(g) / 255.0, f32::from(b) / 255.0, 1.0];
        let buffer = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("yu-backend-wgpu glyph tint"),
            size: 16,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        ctx.queue.write_buffer(&buffer, 0, bytemuck::cast_slice(&data));
        let bind_group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("yu-backend-wgpu glyph tint"),
            layout: self.group_layout(Program::GlyphMask, 1)?,
            entries: &[wgpu::BindGroupEntry {
                binding: 0,
                resource: buffer.as_entire_binding(),
            }],
        });
        self.tint_bind_groups.insert(tint, bind_group);
        Ok(())
    }
}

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
        let group = ctx.checked(BIND_GROUP, "fill bind group", || {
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
