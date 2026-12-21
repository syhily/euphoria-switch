use std::collections::BTreeMap;

use yu_diag::Boundary;
use yu_diag::Diag;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::shaders::exact_compose_wgsl;

mod sequence;

pub(crate) use sequence::ExactBatchItem;
pub(crate) use sequence::ExactSequenceSurface;
pub(crate) use sequence::exact_gpu_params;

const EXACT_UNIFORM_STRIDE: u64 = 256;
const EXACT_UNIFORM_CAPACITY: u64 = 256 * 1024;
const MAX_CACHED_BIND_GROUPS: usize = 256;

#[repr(C)]
#[derive(Clone, Copy, Debug, bytemuck::Pod, bytemuck::Zeroable)]
pub(crate) struct ExactGpuParams {
    pub dst_w: u32,
    pub dst_h: u32,
    pub src_tex_w: u32,
    pub src_tex_h: u32,
    pub mask_tex_w: u32,
    pub mask_tex_h: u32,
    pub clip_x0: i32,
    pub clip_y0: i32,
    pub clip_w: u32,
    pub clip_h: u32,
    pub layer_a: i32,
    pub mode_code: u32,
    pub flags: u32,
    pub t: i32,
    pub ta: i32,
    pub pad0: u32,
    pub left: f32,
    pub top: f32,
    pub dest_w: f32,
    pub dest_h: f32,
    pub uv0: f32,
    pub uv1: f32,
    pub uv2: f32,
    pub uv3: f32,
}

struct CachedBindGroup {
    group: wgpu::BindGroup,
    last_use: u64,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
struct BindGroupKey {
    dst_id: u64,
    scratch_id: u64,
    src_id: u64,
    mask_id: u64,
}

struct ScratchTex {
    tex: wgpu::Texture,
    view: wgpu::TextureView,
    width: u32,
    height: u32,
    id: u64,
}

pub(crate) struct ExactComposer {
    device: wgpu::Device,
    layout: wgpu::BindGroupLayout,
    pipeline: wgpu::ComputePipeline,
    uniform_buf: wgpu::Buffer,
    uniform_cap: u64,
    tbl_views: Vec<wgpu::TextureView>,
    dummy_mask_view: wgpu::TextureView,
    scratch: std::cell::RefCell<Option<ScratchTex>>,
    next_scratch_id: std::cell::Cell<u64>,
    bind_groups: std::cell::RefCell<BTreeMap<BindGroupKey, CachedBindGroup>>,
    uniform_used: std::cell::Cell<u64>,
    clock: std::cell::Cell<u64>,
}

impl ExactComposer {
    pub(crate) fn new(ctx: &GpuContext) -> Result<Self, Diag> {
        let layout = crate::wgpu::layout_entries::create_layout(
            &ctx.device,
            "yu-backend-wgpu exact composite layout",
            &crate::wgpu::layout_entries::exact_composite_entries(),
        );
        let pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("yu-backend-wgpu exact composite pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });

        let scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu exact compose"),
            source: wgpu::ShaderSource::Wgsl(exact_compose_wgsl().into()),
        });
        let pipeline = ctx.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("yu-backend-wgpu exact compose"),
            layout: Some(&pipeline_layout),
            module: &shader,
            entry_point: Some("exact_compose_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(Diag::fatal(code::TARGET, Boundary::Platform)
                .with_detail(format!("exact compose pipeline creation failed: {error}")));
        }

        let uniform_cap = ctx
            .device
            .limits()
            .max_uniform_buffer_binding_size
            .clamp(EXACT_UNIFORM_CAPACITY, 16 * 1024 * 1024);
        let uniform_buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("yu-backend-wgpu exact params ring"),
            size: uniform_cap,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let raw_tables = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../reverse/evidence/cpu_blend_mode_tables.bin"
        ));
        let mut tbl_views = Vec::with_capacity(4);
        for t in 0..4 {
            let mut rgba = vec![0u8; 256 * 256 * 4];
            for y in 0..256usize {
                for x in 0..256usize {
                    for c in 0..4 {
                        let mode = 3 + t * 4 + c;
                        rgba[(y * 256 + x) * 4 + c] = raw_tables[(mode - 3) * 65536 + (y << 8) + x];
                    }
                }
            }
            let tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
                texture_binding_view_dimension: None,
                label: Some("yu-backend-wgpu exact blend LUT"),
                size: wgpu::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
                mip_level_count: 1,
                sample_count: 1,
                dimension: wgpu::TextureDimension::D2,
                format: wgpu::TextureFormat::Rgba8Uint,
                usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
                view_formats: &[],
            });
            ctx.queue.write_texture(
                wgpu::TexelCopyTextureInfo {
                    texture: &tex,
                    mip_level: 0,
                    origin: wgpu::Origin3d::ZERO,
                    aspect: wgpu::TextureAspect::All,
                },
                &rgba,
                wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(256 * 4),
                    rows_per_image: Some(256),
                },
                wgpu::Extent3d {
                    width: 256,
                    height: 256,
                    depth_or_array_layers: 1,
                },
            );
            tbl_views.push(tex.create_view(&wgpu::TextureViewDescriptor::default()));
        }

        let dummy_mask_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            texture_binding_view_dimension: None,
            label: Some("yu-backend-wgpu exact dummy mask"),
            size: wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
            view_formats: &[],
        });
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &dummy_mask_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            &[0, 0, 0, 255],
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(4),
                rows_per_image: Some(1),
            },
            wgpu::Extent3d {
                width: 1,
                height: 1,
                depth_or_array_layers: 1,
            },
        );
        let dummy_mask_view = dummy_mask_tex.create_view(&wgpu::TextureViewDescriptor::default());

        Ok(Self {
            device: ctx.device.clone(),
            layout,
            pipeline,
            uniform_buf,
            uniform_cap,
            tbl_views,
            dummy_mask_view,
            scratch: std::cell::RefCell::new(None),
            next_scratch_id: std::cell::Cell::new(0),
            bind_groups: std::cell::RefCell::new(BTreeMap::new()),
            uniform_used: std::cell::Cell::new(0),
            clock: std::cell::Cell::new(0),
        })
    }

    pub(crate) fn begin_frame(&self) {
        self.uniform_used.set(0);
        self.evict_bind_groups();
    }

    fn evict_bind_groups(&self) {
        let mut groups = self.bind_groups.borrow_mut();
        if groups.len() <= MAX_CACHED_BIND_GROUPS {
            return;
        }
        let now = self.clock.get();
        let keep = MAX_CACHED_BIND_GROUPS / 2;
        groups.retain(|_, entry| now.saturating_sub(entry.last_use) < 8);
        if groups.len() > keep {
            let mut aged: Vec<(u64, BindGroupKey)> = groups.iter().map(|(k, v)| (v.last_use, *k)).collect();
            aged.sort_unstable();
            let excess = groups.len() - keep;
            for (_, k) in aged.into_iter().take(excess) {
                groups.remove(&k);
            }
        }
    }

    pub(crate) fn ensure_sequence_scratch(
        &self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
    ) -> (wgpu::Texture, wgpu::TextureView, u64) {
        let (tex, view, id) = self.ensure_scratch(ctx, width, height);
        (tex, view, id | (1u64 << 63))
    }

    fn ensure_scratch(&self, ctx: &GpuContext, width: u32, height: u32) -> (wgpu::Texture, wgpu::TextureView, u64) {
        {
            let guard = self.scratch.borrow();
            if let Some(s) = guard.as_ref()
                && s.width >= width
                && s.height >= height
            {
                return (s.tex.clone(), s.view.clone(), s.id);
            }
        }
        let tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            texture_binding_view_dimension: None,
            label: Some("yu-backend-wgpu exact compose scratch"),
            size: wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING
                | wgpu::TextureUsages::COPY_SRC
                | wgpu::TextureUsages::COPY_DST
                | wgpu::TextureUsages::TEXTURE_BINDING,
            view_formats: &[],
        });
        let view = tex.create_view(&wgpu::TextureViewDescriptor::default());
        let id = self.next_scratch_id.get().wrapping_add(1);
        self.next_scratch_id.set(id);
        *self.scratch.borrow_mut() = Some(ScratchTex {
            tex: tex.clone(),
            view: view.clone(),
            width,
            height,
            id,
        });
        (tex, view, id)
    }

    fn get_bind_group(&self, key: BindGroupKey, views: [&wgpu::TextureView; 4]) -> wgpu::BindGroup {
        let now = self.clock.get();
        if let Some(entry) = self.bind_groups.borrow_mut().get_mut(&key) {
            entry.last_use = now;
            return entry.group.clone();
        }
        let [scratch_view, src_view, mask_view, dst_view] = views;
        let group = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("yu-backend-wgpu exact composite bind group"),
            layout: &self.layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: wgpu::BindingResource::TextureView(scratch_view),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: wgpu::BindingResource::TextureView(src_view),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: wgpu::BindingResource::TextureView(mask_view),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::Buffer(wgpu::BufferBinding {
                        buffer: &self.uniform_buf,
                        offset: 0,
                        size: wgpu::BufferSize::new(96),
                    }),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[3]),
                },
                wgpu::BindGroupEntry {
                    binding: 8,
                    resource: wgpu::BindingResource::TextureView(dst_view),
                },
            ],
        });
        self.bind_groups.borrow_mut().insert(
            key,
            CachedBindGroup {
                group: group.clone(),
                last_use: now,
            },
        );
        group
    }

    pub(crate) fn encode_draw(&self, ctx: &GpuContext, encoder: &mut wgpu::CommandEncoder, call: ExactDrawCall<'_>) {
        let ExactDrawCall {
            dst_tex,
            dst_view,
            dst_key,
            src_view,
            src_key,
            mask_view,
            mask_key,
            mut params,
        } = call;
        let (dst_w, dst_h) = (dst_tex.width(), dst_tex.height());
        if params.clip_w == 0
            || params.clip_h == 0
            || params.layer_a <= 0
            || dst_w == 0
            || dst_h == 0
            || params.src_tex_w == 0
            || params.src_tex_h == 0
        {
            return;
        }
        if mask_view.is_none() {
            params.mask_tex_w = 0;
            params.mask_tex_h = 0;
        }
        let cx0 = params.clip_x0.max(0).min(dst_w as i32) as u32;
        let cx1 = (params.clip_x0 + params.clip_w as i32).clamp(0, dst_w as i32) as u32;
        let cy0 = params.clip_y0.max(0).min(dst_h as i32) as u32;
        let cy1 = (params.clip_y0 + params.clip_h as i32).clamp(0, dst_h as i32) as u32;
        if cx1 <= cx0 || cy1 <= cy0 {
            return;
        }
        params.clip_x0 = cx0 as i32;
        params.clip_w = cx1 - cx0;
        params.clip_y0 = cy0 as i32;
        params.clip_h = cy1 - cy0;

        let uniform_offset = self.uniform_used.get();
        if uniform_offset + EXACT_UNIFORM_STRIDE > self.uniform_cap {
            return;
        }
        self.uniform_used.set(uniform_offset + EXACT_UNIFORM_STRIDE);
        ctx.queue
            .write_buffer(&self.uniform_buf, uniform_offset, bytemuck::bytes_of(&params));

        self.clock.set(self.clock.get().wrapping_add(1));
        self.evict_bind_groups();

        let (scratch_tex, scratch_view, scratch_id) = self.ensure_scratch(ctx, dst_w, dst_h);
        let has_mask = mask_view.is_some();
        let mask_view_ref = mask_view.unwrap_or(&self.dummy_mask_view);
        let key = BindGroupKey {
            dst_id: scratch_id | (1u64 << 63),
            scratch_id: dst_key,
            src_id: src_key,
            mask_id: if has_mask { mask_key } else { 0 },
        };
        let bg = self.get_bind_group(key, [&scratch_view, src_view, mask_view_ref, dst_view]);

        let seg_workgroups = params.clip_w.div_ceil(8).div_ceil(64).max(1);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("yu-backend-wgpu exact compose pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bg, &[uniform_offset as u32]);
            pass.dispatch_workgroups(seg_workgroups, params.clip_h, 1);
        }

        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &scratch_tex,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: params.clip_x0 as u32,
                    y: params.clip_y0 as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyTextureInfo {
                texture: dst_tex,
                mip_level: 0,
                origin: wgpu::Origin3d {
                    x: params.clip_x0 as u32,
                    y: params.clip_y0 as u32,
                    z: 0,
                },
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::Extent3d {
                width: params.clip_w,
                height: params.clip_h,
                depth_or_array_layers: 1,
            },
        );
    }
}

pub(crate) struct ExactDrawCall<'a> {
    pub dst_tex: &'a wgpu::Texture,
    pub dst_view: &'a wgpu::TextureView,
    pub dst_key: u64,
    pub src_view: &'a wgpu::TextureView,
    pub src_key: u64,
    pub mask_view: Option<&'a wgpu::TextureView>,
    pub mask_key: u64,
    pub params: ExactGpuParams,
}
