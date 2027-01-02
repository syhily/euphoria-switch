mod bind_groups;
mod kernels;
mod scratch;
mod sequence;
use std::collections::BTreeMap;

pub(crate) use bind_groups::BindGroupKey;
pub(crate) use bind_groups::CachedBindGroup;
pub(crate) use scratch::SEQUENCE_SCRATCH_BIT;
pub(crate) use scratch::ScratchTex;
pub(crate) use sequence::ExactBatchItem;
pub(crate) use sequence::ExactSequenceSurface;
pub(crate) use sequence::exact_gpu_params;
use yu_diag::Diag;

pub(crate) use crate::core::exact::ExactCarry;
pub(crate) use crate::core::exact::ExactGpuParams;
use crate::wgpu::device::GpuContext;
use crate::wgpu::exact_compose::kernels::Kernels;

const EXACT_UNIFORM_STRIDE: u64 = 256;

const EXACT_UNIFORM_CAPACITY: u64 = 256 * 1024;

pub(crate) struct ExactComposer {
    device: wgpu::Device,
    layout: wgpu::BindGroupLayout,
    kernels: Kernels,
    prefixes: std::cell::RefCell<wgpu::Buffer>,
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

impl ExactComposer {
    pub(crate) fn new(ctx: &GpuContext, carry: ExactCarry) -> Result<Self, Diag> {
        let layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("yu-backend-wgpu exact composite layout"),
            entries: &yu_shader::layouts::exact_composite_entries(),
        });
        let pipeline_layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("yu-backend-wgpu exact composite pipeline layout"),
            bind_group_layouts: &[Some(&layout)],
            immediate_size: 0,
        });

        let kernels = Kernels::new(ctx, &pipeline_layout, carry)?;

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
            kernels,
            prefixes: std::cell::RefCell::new(Self::prefix_buffer(&ctx.device, 16)),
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

    pub(crate) fn uniform_room(&self) -> usize {
        (self.uniform_cap.saturating_sub(self.uniform_used.get()) / EXACT_UNIFORM_STRIDE) as usize
    }

    pub(crate) fn begin_frame(&self) {
        self.uniform_used.set(0);
        self.evict_bind_groups();
    }

    pub(crate) fn parked_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        if let Some(scratch) = self.scratch.borrow().as_ref() {
            visit(scratch.id, scratch.width as usize * scratch.height as usize * 4);
        }
    }

    pub(crate) fn live_bytes(&self) -> usize {
        let scratch = self.scratch.borrow().as_ref().map_or(0, |s| {
            s.width as usize * s.height as usize * 4 + s.width as usize * s.height as usize * 4
        });
        let tables: usize = self.tbl_views.len() * 64 * 64 * 4;
        self.prefixes.borrow().size() as usize
            + self.uniform_buf.size() as usize
            + scratch
            + tables
            + self.bind_groups.borrow().len() * 64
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
            dst: dst_key,
            scratch: scratch_id | SEQUENCE_SCRATCH_BIT,
            src: src_key,
            mask: if has_mask { mask_key } else { 0 },
        };
        let bg = self.get_bind_group(key, [&scratch_view, src_view, mask_view_ref, dst_view]);

        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("yu-backend-wgpu exact compose pass"),
                timestamp_writes: None,
            });
            pass.set_bind_group(0, &bg, &[uniform_offset as u32]);
            self.kernels.dispatch(&mut pass, &params);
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
