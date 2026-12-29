use yu_diag::Diag;

use crate::wgpu::ScaleFilter;
use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::ScaleVariant;
use crate::wgpu::pipelines::TARGET_FORMAT;
use crate::wgpu::pipelines::layout::fullscreen_pipeline;
use crate::wgpu::pipelines::layout::primitive_state;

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
    pub(crate) fn ensure_scale_pipeline(&mut self, ctx: &GpuContext, filter: ScaleFilter) -> Result<(), Diag> {
        let variant = ScaleVariant::from_filter(filter);
        if self.scale_pipelines[variant.index()].is_some() {
            return Ok(());
        }
        let label = format!("yu-backend-wgpu {}", variant.label());
        let shader = &self.scale_shaders[variant.index()];
        let pipeline = ctx.checked(code::TARGET, "display scale pipeline", || {
            ctx.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
                multiview_mask: None,
                label: Some(&label),
                layout: Some(&self.scale_pipeline_layout),
                vertex: wgpu::VertexState {
                    module: shader,
                    entry_point: Some("vs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    buffers: &[],
                },
                primitive: primitive_state(),
                depth_stencil: None,
                multisample: wgpu::MultisampleState::default(),
                fragment: Some(wgpu::FragmentState {
                    module: shader,
                    entry_point: Some("fs_main"),
                    compilation_options: wgpu::PipelineCompilationOptions::default(),
                    targets: &[Some(wgpu::ColorTargetState {
                        format: TARGET_FORMAT,
                        blend: None,
                        write_mask: wgpu::ColorWrites::ALL,
                    })],
                }),
                cache: None,
            })
        })??;
        self.scale_pipelines[variant.index()] = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub(crate) fn scale_pipeline(&self, filter: ScaleFilter) -> Option<&wgpu::RenderPipeline> {
        let variant = ScaleVariant::from_filter(filter);
        self.scale_pipelines[variant.index()].as_ref()
    }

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
        let key = (texture_id, ScaleVariant::from_filter(filter), uniform.map(f32::to_bits));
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
        let group = ctx.checked(code::TARGET, "scale bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu scale bind group"),
                layout: &self.scale_layout,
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

        self.scale_groups.insert(key, group);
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
            .get(&(texture_id, ScaleVariant::from_filter(filter), uniform.map(f32::to_bits)))
    }

    pub(crate) fn ensure_resample_pipeline(&mut self, ctx: &GpuContext) -> Result<(), Diag> {
        if self.resample_pipeline.is_some() {
            return Ok(());
        }
        let pipeline = ctx.checked(code::TARGET, "resample pipeline", || {
            fullscreen_pipeline(
                ctx,
                "yu-backend-wgpu resample",
                &self.resample_shader,
                &self.resample_pipeline_layout,
            )
        })??;
        self.resample_pipeline = Some(pipeline);
        self.total_pipelines_created += 1;
        Ok(())
    }

    pub(crate) fn resample_pipeline(&self) -> Option<&wgpu::RenderPipeline> {
        self.resample_pipeline.as_ref()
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
        let group = ctx.checked(code::TARGET, "resample bind group", || {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu resample bind group"),
                layout: &self.resample_layout,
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
