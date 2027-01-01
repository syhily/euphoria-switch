use yu_diag::Diag;
use yu_shader::plan::Program;
use yu_shader::plan::program_spec;

use crate::wgpu::device::BIND_GROUP;
use crate::wgpu::device::GpuContext;
use crate::wgpu::pipelines::GroupRef;
use crate::wgpu::pipelines::PipelineCache;

pub(crate) struct LayerMergeBindParams {
    pub src_layer_alpha: u32,
    pub dst_layer_alpha: u32,
    pub origin: (u32, u32),
    pub dx: i32,
    pub dy: i32,
}

pub(crate) struct CompositeBindParams {
    pub mode: u32,
    pub src_layer_alpha: u32,
    pub dst_layer_alpha: u32,
    pub dx: i32,
    pub dy: i32,
}

impl PipelineCache {
    pub(crate) fn create_composite_bind_group(
        &mut self,
        ctx: &GpuContext,
        lower: &wgpu::TextureView,
        upper: &wgpu::TextureView,
        params: CompositeBindParams,
        lower_id: u64,
        upper_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let CompositeBindParams {
            mode,
            src_layer_alpha,
            dst_layer_alpha,
            dx,
            dy,
        } = params;
        let uniform = [mode, src_layer_alpha, dst_layer_alpha, dx as u32, dy as u32, 0, 0, 0];
        let mut words = [0u32; 12];
        words[..8].copy_from_slice(&uniform);
        self.create_param_group(
            ctx,
            Program::Composite,
            [lower_id, upper_id, 0, 0],
            words,
            &[lower, upper],
        )
    }

    pub(crate) fn create_layer_merge_bind_group(
        &mut self,
        ctx: &GpuContext,
        lower: &wgpu::TextureView,
        upper: &wgpu::TextureView,
        params: LayerMergeBindParams,
        lower_id: u64,
        upper_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let LayerMergeBindParams {
            src_layer_alpha,
            dst_layer_alpha,
            origin,
            dx,
            dy,
        } = params;
        let uniform = [
            src_layer_alpha,
            dst_layer_alpha,
            dx as u32,
            dy as u32,
            origin.0,
            origin.1,
            0,
            0,
        ];
        let mut words = [0u32; 12];
        words[..8].copy_from_slice(&uniform);
        self.create_param_group(ctx, Program::Merge, [lower_id, upper_id, 0, 0], words, &[lower, upper])
    }
}

pub(crate) struct LerpBindParams {
    pub tex_ids: [u64; 2],
    pub f: u32,
    pub output_width: u32,
}

pub(crate) struct AnchorTransitionBindParams {
    pub tex_ids: [u64; 4],
    pub mode: u32,
    pub dx: i32,
    pub dy: i32,
    pub progress: i32,
    pub contrast: i32,
}

impl PipelineCache {
    pub(crate) fn create_lerp_bind_group(
        &mut self,
        ctx: &GpuContext,
        views: [&wgpu::TextureView; 2],
        params: LerpBindParams,
    ) -> Result<wgpu::BindGroup, Diag> {
        let LerpBindParams {
            tex_ids,
            f,
            output_width,
        } = params;
        let mut words = [0u32; 12];
        words[0] = f;
        words[1] = output_width;
        self.create_param_group(ctx, Program::Lerp, [tex_ids[0], tex_ids[1], 0, 0], words, &views)
    }

    pub(crate) fn create_anchor_transition_bind_group(
        &mut self,
        ctx: &GpuContext,
        views: [&wgpu::TextureView; 4],
        params: AnchorTransitionBindParams,
    ) -> Result<wgpu::BindGroup, Diag> {
        let AnchorTransitionBindParams {
            tex_ids,
            mode,
            dx,
            dy,
            progress,
            contrast,
        } = params;
        let mut words = [0u32; 12];
        words[0] = mode;
        words[1] = dx as u32;
        words[2] = dy as u32;
        words[3] = progress as u32;
        words[4] = contrast as u32;
        self.create_param_group(ctx, Program::Transition, tex_ids, words, &views)
    }
}

impl PipelineCache {
    pub(crate) fn create_transform_bind_group(
        &mut self,
        ctx: &GpuContext,
        view: &wgpu::TextureView,
        params: [i32; 4],
        m: [f32; 4],
        n: [u32; 4],
        texture_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let words: [u32; 12] = [
            params[0] as u32,
            params[1] as u32,
            params[2] as u32,
            params[3] as u32,
            m[0].to_bits(),
            m[1].to_bits(),
            m[2].to_bits(),
            m[3].to_bits(),
            n[0],
            n[1],
            n[2],
            n[3],
        ];
        self.create_param_group(ctx, Program::Transform, [texture_id, 0, 0, 0], words, &[view])
    }
}

pub struct ResampleBindGroupRequest<'a> {
    pub view: &'a wgpu::TextureView,

    pub region: (i64, i64, i64, i64),

    pub dst: (u32, u32),

    pub bilinear: bool,

    pub map_mode: u32,

    pub map: wgpu::BindingResource<'a>,
}

impl PipelineCache {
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
            map,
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
        let layout = self.group_layout(Program::Resample, 0)?;
        let group = ctx.checked(BIND_GROUP, "resample bind group", || {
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
                        resource: map,
                    },
                ],
            })
        })?;
        self.total_bind_groups_created += 1;
        Ok(group)
    }
}

pub(crate) struct Size4Params {
    pub mode: u32,
    pub ratio: i32,
    pub left: i32,
    pub top: i32,

    pub dst_w: i32,
    pub dst_h: i32,
    pub region_w: i32,
    pub region_h: i32,
}

impl PipelineCache {
    pub(crate) fn create_size4_bind_group(
        &mut self,
        ctx: &GpuContext,
        view: &wgpu::TextureView,
        params: &Size4Params,
        texture_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let words = [
            params.mode,
            params.ratio as u32,
            params.left as u32,
            params.top as u32,
            params.dst_w as u32,
            params.dst_h as u32,
            params.region_w as u32,
            params.region_h as u32,
            0,
            0,
            0,
            0,
        ];
        self.create_param_group(ctx, Program::Size4, [texture_id, 0, 0, 0], words, &[view])
    }

    pub(crate) fn create_rotate_bind_group(
        &mut self,
        ctx: &GpuContext,
        view: &wgpu::TextureView,
        fixed: &yu_gfx::surface::rotation::RotationFixed,
        texture_id: u64,
    ) -> Result<wgpu::BindGroup, Diag> {
        let words = [
            fixed.mode,
            fixed.lt180,
            fixed.w as u32,
            fixed.h as u32,
            fixed.s as u32,
            fixed.c as u32,
            fixed.base_x as u32,
            fixed.base_y as u32,
            fixed.p0x as u32,
            fixed.p0y as u32,
            fixed.p1x as u32,
            fixed.p1y as u32,
        ];
        self.create_param_group(ctx, Program::Rotate, [texture_id, 0, 0, 0], words, &[view])
    }
}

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
    ctx.checked(BIND_GROUP, "param bind group", || {
        ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("yu-backend-wgpu cached param bind group"),
            layout,
            entries: &entries,
        })
    })
}
