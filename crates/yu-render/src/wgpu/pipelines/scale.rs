use yu_diag::Diag;
use yu_shader::plan::Program;

use crate::wgpu::ScaleFilter;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::GroupRef;
use crate::wgpu::pipelines::PipelineCache;

pub(super) const MAX_SCALE_GROUPS: usize = 1024;

pub struct ResampleBindGroupRequest<'a> {
    pub view: &'a wgpu::TextureView,
    pub region: (i64, i64, i64, i64),
    pub dst: (u32, u32),
    pub bilinear: bool,
    pub map_mode: u32,
    pub map_table: &'a [i32],
}

impl PipelineCache {
    pub(crate) fn ensure_scale_bind_group(
        &mut self,
        ctx: &GpuContext,
        texture_id: u64,
        view: &wgpu::TextureView,
        filter: ScaleFilter,
        tex_size: [f32; 2],
        param: [f32; 2],
    ) -> Result<(), Diag> {
        let uniform = [tex_size[0], tex_size[1], param[0], param[1]];
        let key = (texture_id, filter.program(), uniform.map(f32::to_bits));
        if self.scale_groups.contains_key(&key) {
            return Ok(());
        }
        let buffer = wgpu::util::DeviceExt::create_buffer_init(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu scale uniform"),
                contents: bytemuck::cast_slice(&uniform),
                usage: wgpu::BufferUsages::UNIFORM,
            },
        );
        let layout = self.group_layout(filter.program(), 0)?;
        let group = ctx.checked(code::BIND_GROUP, "scale bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu scale bind group"),
                layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::Sampler(&self.samplers[FilterKind::Point as usize]),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: buffer.as_entire_binding(),
                    },
                ],
            })
        })?;
        let evicted = self.scale_groups.insert(key, group);
        self.index_group([key.0], GroupRef::Scale(key.0, key.1, key.2));
        self.forget_evicted(
            evicted
                .into_iter()
                .map(|(texture, program, params)| GroupRef::Scale(texture, program, params)),
        );
        self.total_bind_groups_created += 1;
        Ok(())
    }

    pub(crate) fn scale_bind_group(
        &self,
        texture_id: u64,
        filter: ScaleFilter,
        tex_size: [f32; 2],
        param: [f32; 2],
    ) -> Option<&wgpu::BindGroup> {
        let uniform = [tex_size[0], tex_size[1], param[0], param[1]];
        self.scale_groups
            .get(&(texture_id, filter.program(), uniform.map(f32::to_bits)))
    }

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
            map_table,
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
        let fallback_table;
        let table_bytes: &[u8] = if map_table.is_empty() {
            fallback_table = [0u8; 16];
            &fallback_table
        } else {
            bytemuck::cast_slice(map_table)
        };
        let map_buffer = wgpu::util::DeviceExt::create_buffer_init(
            &ctx.device,
            &wgpu::util::BufferInitDescriptor {
                label: Some("yu-backend-wgpu resample map"),
                contents: table_bytes,
                usage: wgpu::BufferUsages::STORAGE,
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
                        resource: map_buffer.as_entire_binding(),
                    },
                ],
            })
        })?;
        self.total_bind_groups_created += 1;
        Ok(group)
    }
}
