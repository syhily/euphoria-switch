use yu_diag::Boundary;
use yu_diag::Diag;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::shaders::exact_main_wgsl;
use crate::wgpu::shaders::exact_prep_wgsl;
use crate::wgpu::shaders::exact_sample_wgsl;

const EXACT_UNIFORM_BYTES: u64 = 256;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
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

pub(crate) struct ExactComposer {
    layout: wgpu::BindGroupLayout,
    sample_pipeline: wgpu::ComputePipeline,
    pipelines: std::cell::RefCell<Vec<Option<(wgpu::ComputePipeline, wgpu::ComputePipeline)>>>,
    pipeline_layout: wgpu::PipelineLayout,
    tbl_views: Vec<wgpu::TextureView>,
    dummy_mask_view: wgpu::TextureView,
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
        let sample_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu exact sample"),
            source: wgpu::ShaderSource::Wgsl(exact_sample_wgsl().into()),
        });
        let sample_pipeline = ctx.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("yu-backend-wgpu exact sample"),
            layout: Some(&pipeline_layout),
            module: &sample_shader,
            entry_point: Some("sample_rows"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        if let Some(error) = pollster::block_on(scope.pop()) {
            return Err(Diag::fatal(code::TARGET, Boundary::Platform)
                .with_detail(format!("exact sample pipeline creation failed: {error}")));
        }

        let raw_tables = include_bytes!(concat!(
            env!("CARGO_MANIFEST_DIR"),
            "/../../reverse/evidence/cpu_blend_mode_tables.bin"
        ));
        let mut tbl_views = Vec::new();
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
            layout,
            sample_pipeline,
            pipelines: std::cell::RefCell::new(vec![None; 19]),
            pipeline_layout,
            tbl_views,
            dummy_mask_view,
        })
    }

    pub(crate) fn encode_draw(&self, ctx: &GpuContext, encoder: &mut wgpu::CommandEncoder, call: ExactDrawCall<'_>) {
        let ExactDrawCall {
            dst_tex,
            src_view,
            mask_view,
            mut params,
        } = call;
        let (dst_w, dst_h) = (dst_tex.width(), dst_tex.height());
        let (src_w, src_h) = (params.src_tex_w, params.src_tex_h);
        let (mask_w, mask_h) = (params.mask_tex_w, params.mask_tex_h);
        if params.clip_w == 0
            || params.clip_h == 0
            || params.layer_a <= 0
            || dst_w == 0
            || dst_h == 0
            || src_w == 0
            || src_h == 0
        {
            return;
        }
        params.src_tex_w = src_w;
        params.src_tex_h = src_h;
        if mask_view.is_some() {
            params.mask_tex_w = mask_w;
            params.mask_tex_h = mask_h;
        } else {
            params.mask_tex_w = 0;
            params.mask_tex_h = 0;
        }
        let mode = params.mode_code.min(18) as usize;
        let cx0 = params.clip_x0.max(0).min(dst_w as i32) as u32;
        let cx1 = (params.clip_x0 + params.clip_w as i32).clamp(0, dst_w as i32) as u32;
        let cy0 = params.clip_y0.max(0).min(dst_h as i32) as u32;
        let cy1 = (params.clip_y0 + params.clip_h as i32).clamp(0, dst_h as i32) as u32;
        if cx1 <= cx0 || cy1 <= cy0 {
            return;
        }
        let mut p = params;
        p.clip_x0 = cx0 as i32;
        p.clip_w = cx1 - cx0;
        p.clip_y0 = cy0 as i32;
        p.clip_h = cy1 - cy0;
        self.encode_chunk(
            ctx,
            encoder,
            ExactChunk {
                dst_tex,
                src_view,
                mask_view: mask_view.unwrap_or(&self.dummy_mask_view),
                params: p,
                mode,
            },
        );
    }

    fn ensure_mode_pipelines(&self, ctx: &GpuContext, mode: usize) -> (wgpu::ComputePipeline, wgpu::ComputePipeline) {
        if let Some(pair) = self.pipelines.borrow()[mode].as_ref() {
            return pair.clone();
        }
        let scope = ctx.device.push_error_scope(wgpu::ErrorFilter::Validation);
        let prep_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu exact prep"),
            source: wgpu::ShaderSource::Wgsl(exact_prep_wgsl(mode as u32).into()),
        });
        let main_shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("yu-backend-wgpu exact main"),
            source: wgpu::ShaderSource::Wgsl(exact_main_wgsl(mode as u32).into()),
        });
        let prep = ctx.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("yu-backend-wgpu exact prep"),
            layout: Some(&self.pipeline_layout),
            module: &prep_shader,
            entry_point: Some("prep_row_states"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let main = ctx.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("yu-backend-wgpu exact main"),
            layout: Some(&self.pipeline_layout),
            module: &main_shader,
            entry_point: Some("exact_row_main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        if let Some(error) = pollster::block_on(scope.pop()) {
            log::error!(target: "yu-render", "exact pipeline mode {mode} error: {error}");
        }
        let pair = (prep, main);
        self.pipelines.borrow_mut()[mode] = Some(pair.clone());
        pair
    }

    fn encode_chunk(&self, ctx: &GpuContext, encoder: &mut wgpu::CommandEncoder, chunk: ExactChunk<'_>) {
        let ExactChunk {
            dst_tex,
            src_view,
            mask_view,
            mut params,
            mode,
        } = chunk;
        let (prep_pipe, main_pipe) = self.ensure_mode_pipelines(ctx, mode);
        let masked = (params.flags & 2) != 0;
        let job_pixel = (params.flags & 1) != 0;
        let carry_masked = masked
            && !job_pixel
            && mode == 0
            && params.t != 0
            && params.t < 256
            && (((params.layer_a & 0xffff) << 16) >> 24) == 1
            && params.ta != 256;
        let carry_unmasked = !masked && job_pixel && params.layer_a >= 256 && mode == 0 && (params.flags & 256) == 0;
        let needs_carry = carry_masked || carry_unmasked;
        if needs_carry {
            params.flags |= 1024;
        }

        let ub = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("yu-backend-wgpu exact params"),
            size: EXACT_UNIFORM_BYTES.max(std::mem::size_of::<ExactGpuParams>() as u64),
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        ctx.queue.write_buffer(&ub, 0, bytemuck::bytes_of(&params));

        let words = (params.clip_h * params.clip_w * 4) as u64;
        let mk_buf = |label| {
            ctx.device.create_buffer(&wgpu::BufferDescriptor {
                label: Some(label),
                size: words * 4,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let buf_dst = mk_buf("yu-backend-wgpu exact dst line");
        let buf_src = mk_buf("yu-backend-wgpu exact src line");
        let buf_mask = mk_buf("yu-backend-wgpu exact mask line");
        let rs_buf = ctx.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("yu-backend-wgpu exact row states"),
            size: (params.clip_h.max(1) * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });

        let out_tex = ctx.device.create_texture(&wgpu::TextureDescriptor {
            texture_binding_view_dimension: None,
            label: Some("yu-backend-wgpu exact out scratch"),
            size: wgpu::Extent3d {
                width: dst_tex.width(),
                height: dst_tex.height(),
                depth_or_array_layers: 1,
            },
            mip_level_count: 1,
            sample_count: 1,
            dimension: wgpu::TextureDimension::D2,
            format: wgpu::TextureFormat::Rgba8Unorm,
            usage: wgpu::TextureUsages::STORAGE_BINDING | wgpu::TextureUsages::COPY_SRC,
            view_formats: &[],
        });
        let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());
        let dst_read_view = dst_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let make_bg = |dst_buf: &wgpu::Buffer| {
            ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: Some("yu-backend-wgpu exact composite bind group"),
                layout: &self.layout,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&out_view),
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
                        resource: ub.as_entire_binding(),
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
                        resource: dst_buf.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 9,
                        resource: buf_src.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 10,
                        resource: buf_mask.as_entire_binding(),
                    },
                    wgpu::BindGroupEntry {
                        binding: 11,
                        resource: wgpu::BindingResource::TextureView(&dst_read_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 12,
                        resource: rs_buf.as_entire_binding(),
                    },
                ],
            })
        };
        let bg = make_bg(&buf_dst);

        let sample_workgroups = (params.clip_h * params.clip_w).div_ceil(64);
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("yu-backend-wgpu exact sample pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.sample_pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(sample_workgroups, 1, 1);
        }
        if needs_carry {
            let buf_dst_work = mk_buf("yu-backend-wgpu exact dst line work");
            encoder.copy_buffer_to_buffer(&buf_dst, 0, &buf_dst_work, 0, words * 4);
            let work_bg = make_bg(&buf_dst_work);
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("yu-backend-wgpu exact prep pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&prep_pipe);
            pass.set_bind_group(0, &work_bg, &[]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("yu-backend-wgpu exact main pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&main_pipe);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(params.clip_h, 1, 1);
        }
        encoder.copy_texture_to_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &out_tex,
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
    pub src_view: &'a wgpu::TextureView,
    pub mask_view: Option<&'a wgpu::TextureView>,
    pub params: ExactGpuParams,
}

struct ExactChunk<'a> {
    dst_tex: &'a wgpu::Texture,
    src_view: &'a wgpu::TextureView,
    mask_view: &'a wgpu::TextureView,
    params: ExactGpuParams,
    mode: usize,
}
