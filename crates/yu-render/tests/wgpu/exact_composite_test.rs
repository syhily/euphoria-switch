#![cfg(all(feature = "backend-wgpu", feature = "backend-soft"))]

use yu_gfx::BlendMode;
use yu_gfx::FilterMode;
use yu_render::soft::render::DrawImageStyle;
use yu_render::soft::render::ImageRef;
use yu_render::soft::render::TransitionMask;
use yu_render::soft::render::draw_image;

#[repr(C)]
#[derive(Clone, Copy, bytemuck::Pod, bytemuck::Zeroable)]
struct ExactParamsGpu {
    dst_w: u32,
    dst_h: u32,
    src_tex_w: u32,
    src_tex_h: u32,
    mask_tex_w: u32,
    mask_tex_h: u32,
    clip_x0: i32,
    clip_y0: i32,
    clip_w: u32,
    clip_h: u32,
    layer_a: i32,
    mode_code: u32,
    flags: u32,
    t: i32,
    ta: i32,
    pad0: u32,
    left: f32,
    top: f32,
    dest_w: f32,
    dest_h: f32,
    uv0: f32,
    uv1: f32,
    uv2: f32,
    uv3: f32,
}

fn create_tex(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
    w: u32,
    h: u32,
    rgba: &[u8],
    extra_usage: wgpu::TextureUsages,
) -> wgpu::Texture {
    let tex = device.create_texture(&wgpu::TextureDescriptor {
        texture_binding_view_dimension: None,
        label: Some("exact-test-src"),
        size: wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING
            | wgpu::TextureUsages::COPY_DST
            | wgpu::TextureUsages::COPY_SRC
            | extra_usage,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &tex,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        rgba,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(w * 4),
            rows_per_image: Some(h),
        },
        wgpu::Extent3d {
            width: w,
            height: h,
            depth_or_array_layers: 1,
        },
    );
    tex
}

struct ExactGpu {
    device: wgpu::Device,
    queue: wgpu::Queue,
    sample_pipe: wgpu::ComputePipeline,
    prep_pipes: Vec<wgpu::ComputePipeline>,
    main_pipes: Vec<wgpu::ComputePipeline>,
    tbl_views: Vec<wgpu::TextureView>,
}

impl ExactGpu {
    fn new() -> Self {
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&wgpu::RequestAdapterOptions {
            power_preference: wgpu::PowerPreference::HighPerformance,
            compatible_surface: None,
            force_fallback_adapter: false,
            apply_limit_buckets: false,
        }))
        .expect("adapter");
        let (device, queue) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default())).expect("device");
        let comp_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: None,
            entries: &exact_comp_bgl_entries(),
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&comp_layout)],
            immediate_size: 0,
        });
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let sample_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("exact_sample"),
            source: wgpu::ShaderSource::Wgsl(yu_render::wgpu::shaders::exact_sample_wgsl().into()),
        });
        let sample_pipe = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: Some(&pipeline_layout),
            module: &sample_module,
            entry_point: Some("sample_rows"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        let mut prep_pipes = Vec::new();
        let mut main_pipes = Vec::new();
        for mode in 0..19u32 {
            let prep_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("exact_prep"),
                source: wgpu::ShaderSource::Wgsl(yu_render::wgpu::shaders::exact_prep_wgsl(mode).into()),
            });
            let main_module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
                label: Some("exact_main"),
                source: wgpu::ShaderSource::Wgsl(yu_render::wgpu::shaders::exact_main_wgsl(mode).into()),
            });
            prep_pipes.push(device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: Some(&pipeline_layout),
                module: &prep_module,
                entry_point: Some("prep_row_states"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            }));
            main_pipes.push(device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
                label: None,
                layout: Some(&pipeline_layout),
                module: &main_module,
                entry_point: Some("exact_row_main"),
                compilation_options: wgpu::PipelineCompilationOptions::default(),
                cache: None,
            }));
        }
        if let Some(err) = pollster::block_on(scope.pop()) {
            panic!("wgpu pipeline validation error: {err:?}");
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
            let tex = device.create_texture(&wgpu::TextureDescriptor {
                texture_binding_view_dimension: None,
                label: Some("tbl"),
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
            queue.write_texture(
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
        Self {
            device,
            queue,
            sample_pipe,
            prep_pipes,
            main_pipes,
            tbl_views,
        }
    }

    fn run_case(&self, call: ExactRunCall<'_>) -> Vec<u8> {
        let ExactRunCall {
            dst_rgba,
            dst_w,
            dst_h,
            src_rgba,
            src_w,
            src_h,
            mask_rgba,
            mask_w,
            mask_h,
            params,
        } = call;
        let target_tex = create_tex(
            &self.device,
            &self.queue,
            dst_w,
            dst_h,
            dst_rgba,
            wgpu::TextureUsages::RENDER_ATTACHMENT | wgpu::TextureUsages::STORAGE_BINDING,
        );
        let src_tex = create_tex(
            &self.device,
            &self.queue,
            src_w,
            src_h,
            src_rgba,
            wgpu::TextureUsages::empty(),
        );
        let mask_tex = match mask_rgba {
            Some(m) => create_tex(
                &self.device,
                &self.queue,
                mask_w,
                mask_h,
                m,
                wgpu::TextureUsages::empty(),
            ),
            None => create_tex(
                &self.device,
                &self.queue,
                1,
                1,
                &[0, 0, 0, 255],
                wgpu::TextureUsages::empty(),
            ),
        };
        let target_read_view = target_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let masked = (params.flags & 2) != 0;
        let job_pixel = (params.flags & 1) != 0;
        let mode_idx = params.mode_code.min(18) as usize;
        let carry_masked = masked
            && !job_pixel
            && params.mode_code == 0
            && params.t != 0
            && params.t < 256
            && (((params.layer_a & 0xffff) << 16) >> 24) == 1
            && params.ta != 256;
        let carry_unmasked =
            !masked && job_pixel && params.layer_a >= 256 && params.mode_code == 0 && (params.flags & 256) == 0;
        let needs_carry = carry_masked || carry_unmasked;
        let mut eff_params = *params;
        if needs_carry {
            eff_params.flags |= 1024;
        }

        let words = (params.clip_h * params.clip_w * 4) as u64;
        let mk_buf = || {
            self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: words * 4,
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
                mapped_at_creation: false,
            })
        };
        let buf_dst = mk_buf();
        let buf_src = mk_buf();
        let buf_mask = mk_buf();
        let rs_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (params.clip_h.max(1) * 16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let uniform_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: std::mem::size_of::<ExactParamsGpu>() as u64,
            usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue
            .write_buffer(&uniform_buf, 0, bytemuck::bytes_of(&eff_params));

        let out_tex = create_tex(
            &self.device,
            &self.queue,
            dst_w,
            dst_h,
            &vec![0u8; (dst_w * dst_h * 4) as usize],
            wgpu::TextureUsages::STORAGE_BINDING,
        );
        let out_view = out_tex.create_view(&wgpu::TextureViewDescriptor::default());

        let bgl = self.main_pipes[mode_idx].get_bind_group_layout(0);
        let make_bg = |dst_buf: &wgpu::Buffer| {
            self.device.create_bind_group(&wgpu::BindGroupDescriptor {
                label: None,
                layout: &bgl,
                entries: &[
                    wgpu::BindGroupEntry {
                        binding: 0,
                        resource: wgpu::BindingResource::TextureView(&out_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 1,
                        resource: wgpu::BindingResource::TextureView(
                            &src_tex.create_view(&wgpu::TextureViewDescriptor::default()),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 2,
                        resource: wgpu::BindingResource::TextureView(
                            &mask_tex.create_view(&wgpu::TextureViewDescriptor::default()),
                        ),
                    },
                    wgpu::BindGroupEntry {
                        binding: 3,
                        resource: uniform_buf.as_entire_binding(),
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
                        resource: wgpu::BindingResource::TextureView(&target_read_view),
                    },
                    wgpu::BindGroupEntry {
                        binding: 12,
                        resource: rs_buf.as_entire_binding(),
                    },
                ],
            })
        };
        let bg = make_bg(&buf_dst);
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: None,
                timestamp_writes: None,
            });
            pass.set_bind_group(0, &bg, &[]);
            pass.set_pipeline(&self.sample_pipe);
            pass.dispatch_workgroups((params.clip_h * params.clip_w).div_ceil(64), 1, 1);
        }
        if needs_carry {
            let buf_dst_work = mk_buf();
            enc.copy_buffer_to_buffer(&buf_dst, 0, &buf_dst_work, 0, words * 4);
            let work_bg = make_bg(&buf_dst_work);
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: None,
                timestamp_writes: None,
            });
            pass.set_bind_group(0, &work_bg, &[]);
            pass.set_pipeline(&self.prep_pipes[mode_idx]);
            pass.dispatch_workgroups(1, 1, 1);
        }
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: None,
                timestamp_writes: None,
            });
            pass.set_bind_group(0, &bg, &[]);
            pass.set_pipeline(&self.main_pipes[mode_idx]);
            pass.dispatch_workgroups(params.clip_h, 1, 1);
        }
        enc.copy_texture_to_texture(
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
                texture: &target_tex,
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
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: (padded_bpr(dst_w) * dst_h) as u64,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        enc.copy_texture_to_buffer(
            wgpu::TexelCopyTextureInfo {
                texture: &target_tex,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            wgpu::TexelCopyBufferInfo {
                buffer: &readback,
                layout: wgpu::TexelCopyBufferLayout {
                    offset: 0,
                    bytes_per_row: Some(padded_bpr(dst_w)),
                    rows_per_image: Some(dst_h),
                },
            },
            wgpu::Extent3d {
                width: dst_w,
                height: dst_h,
                depth_or_array_layers: 1,
            },
        );
        self.queue.submit(Some(enc.finish()));
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| ());
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let out = {
            let raw = slice.get_mapped_range().unwrap();
            let bpr = padded_bpr(dst_w) as usize;
            let mut out = Vec::with_capacity((dst_w * dst_h * 4) as usize);
            for y in 0..dst_h as usize {
                out.extend_from_slice(&raw[y * bpr..y * bpr + (dst_w * 4) as usize]);
            }
            out
        };
        readback.unmap();
        out
    }
}

fn exact_comp_bgl_entries() -> Vec<wgpu::BindGroupLayoutEntry> {
    let tex_f = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let tex_u = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Texture {
            sample_type: wgpu::TextureSampleType::Uint,
            view_dimension: wgpu::TextureViewDimension::D2,
            multisampled: false,
        },
        count: None,
    };
    let storage_rw = |binding| wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only: false },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    };
    vec![
        wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::StorageTexture {
                access: wgpu::StorageTextureAccess::WriteOnly,
                format: wgpu::TextureFormat::Rgba8Unorm,
                view_dimension: wgpu::TextureViewDimension::D2,
            },
            count: None,
        },
        tex_f(1),
        tex_f(2),
        wgpu::BindGroupLayoutEntry {
            binding: 3,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Uniform,
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        },
        tex_u(4),
        tex_u(5),
        tex_u(6),
        tex_u(7),
        storage_rw(8),
        storage_rw(9),
        storage_rw(10),
        tex_f(11),
        storage_rw(12),
    ]
}

fn padded_bpr(w: u32) -> u32 {
    (w * 4).div_ceil(256) * 256
}

fn pseudo_rng(state: &mut u32) -> u32 {
    *state = state.wrapping_mul(1664525).wrapping_add(1013904223);
    *state >> 8
}

#[test]
fn wgpu_exact_compositor_matches_soft_draw_image_pixel_for_pixel() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let gpu = ExactGpu::new();
    let mut rng = 0x1234_5678u32;

    let dst_w = 29u32;
    let dst_h = 11u32;
    let base_dst: Vec<u8> = (0..dst_w * dst_h)
        .flat_map(|_| {
            [
                (pseudo_rng(&mut rng) & 255) as u8,
                (pseudo_rng(&mut rng) & 255) as u8,
                (pseudo_rng(&mut rng) & 255) as u8,
                (pseudo_rng(&mut rng) & 255) as u8,
            ]
        })
        .collect();

    let mut comparisons = 0usize;
    let mut mismatch_cases = 0usize;
    let mut max_abs_diff = 0i32;

    let modes = BlendMode::ALL;
    for &mode in &modes {
        for layer_a in [1i16, 64, 128, 200, 255, 256] {
            for pixel_alpha in [false, true] {
                for &(src_w, src_h, dw, dh, x, y, filter) in &[
                    (29u32, 11u32, 29.0f64, 11.0f64, 0i32, 0i32, FilterMode::Point),
                    (13, 7, 19.0, 9.0, 3, 1, FilterMode::Point),
                    (13, 7, 19.0, 9.0, 3, 1, FilterMode::Linear),
                    (35, 13, 29.0, 11.0, 0, 0, FilterMode::Linear),
                ] {
                    let mut src = vec![0u8; (src_w * src_h * 4) as usize];
                    for px in src.as_chunks_mut::<4>().0 {
                        px[0] = (pseudo_rng(&mut rng) & 255) as u8;
                        px[1] = (pseudo_rng(&mut rng) & 255) as u8;
                        px[2] = (pseudo_rng(&mut rng) & 255) as u8;
                        px[3] = if pixel_alpha {
                            (pseudo_rng(&mut rng) % 256) as u8
                        } else {
                            255
                        };
                    }
                    let mut soft_dst = yu_render::soft::Surface {
                        width: dst_w,
                        height: dst_h,
                        rgba: base_dst.clone(),
                    };
                    draw_image(
                        &mut soft_dst,
                        ImageRef {
                            width: src_w,
                            height: src_h,
                            rgba: &src,
                        },
                        DrawImageStyle {
                            x: f64::from(x),
                            y: f64::from(y),
                            dest_width: dw,
                            dest_height: dh,
                            layer_a,
                            blend: mode,
                            filter,
                            pixel_alpha,
                        },
                        None,
                    );

                    let left = if dw < 0.0 { x as f64 + dw } else { x as f64 };
                    let top = if dh < 0.0 { y as f64 + dh } else { y as f64 };
                    let width = dw.abs();
                    let height = dh.abs();
                    let clip_x0 = (left.floor() as i64).max(0);
                    let clip_y0 = (top.floor() as i64).max(0);
                    let clip_x1 = ((left + width).ceil() as i64).min(i64::from(dst_w));
                    let clip_y1 = ((top + height).ceil() as i64).min(i64::from(dst_h));
                    if clip_x1 <= clip_x0 || clip_y1 <= clip_y0 {
                        continue;
                    }
                    let integral =
                        left.fract() == 0.0 && top.fract() == 0.0 && width.fract() == 0.0 && height.fract() == 0.0;
                    let mut flags = 0u32;
                    if pixel_alpha {
                        flags |= 1;
                    }

                    if filter != FilterMode::Point {
                        flags |= 16;
                    }
                    if integral {
                        flags |= 512;
                    }
                    let gpu_params = ExactParamsGpu {
                        dst_w,
                        dst_h,
                        src_tex_w: src_w,
                        src_tex_h: src_h,
                        mask_tex_w: 0,
                        mask_tex_h: 0,
                        clip_x0: clip_x0 as i32,
                        clip_y0: clip_y0 as i32,
                        clip_w: (clip_x1 - clip_x0) as u32,
                        clip_h: (clip_y1 - clip_y0) as u32,
                        layer_a: i32::from(layer_a),
                        mode_code: u32::from(mode.code()),
                        flags,
                        t: 0,
                        ta: 0,
                        pad0: 0,
                        left: left as f32,
                        top: top as f32,
                        dest_w: if dw < 0.0 { dw } else { width } as f32,
                        dest_h: if dh < 0.0 { dh } else { height } as f32,
                        uv0: 0.0,
                        uv1: 0.0,
                        uv2: 1.0,
                        uv3: 1.0,
                    };
                    let gpu_out = gpu.run_case(ExactRunCall {
                        dst_rgba: &base_dst,
                        dst_w,
                        dst_h,
                        src_rgba: &src,
                        src_w,
                        src_h,
                        mask_rgba: None,
                        mask_w: 0,
                        mask_h: 0,
                        params: &gpu_params,
                    });
                    let mut any = false;
                    for (a, b) in soft_dst.rgba.iter().zip(gpu_out.iter()) {
                        let d = (i32::from(*a) - i32::from(*b)).abs();
                        if d > 0 {
                            any = true;
                            max_abs_diff = max_abs_diff.max(d);
                        }
                    }
                    if any {
                        mismatch_cases += 1;
                        if mismatch_cases <= 8 {
                            let first_diff = soft_dst
                                .rgba
                                .iter()
                                .zip(gpu_out.iter())
                                .enumerate()
                                .find(|(_, (a, b))| a != b)
                                .map(|(i, (a, b))| (i / 4, i % 4, a, b));
                            eprintln!(
                                "MISMATCH mode={mode:?} A={layer_a} pa={pixel_alpha} filter={filter:?} x={x} y={y} dw={dw} dh={dh}: max_d={max_abs_diff} first={first_diff:?}"
                            );
                        }
                    }
                    comparisons += 1;
                }
            }
        }
    }

    let mask_w = 11u32;
    let mask_h = 8u32;
    let mut mask_rgba = vec![0u8; (mask_w * mask_h * 4) as usize];
    for px in mask_rgba.as_chunks_mut::<4>().0 {
        px[0] = (pseudo_rng(&mut rng) % 256) as u8;
        px[1] = (pseudo_rng(&mut rng) % 256) as u8;
        px[2] = (pseudo_rng(&mut rng) % 256) as u8;
        px[3] = 255;
    }
    let src_w = 15u32;
    let src_h = 9u32;
    let mut src = vec![0u8; (src_w * src_h * 4) as usize];
    for px in src.as_chunks_mut::<4>().0 {
        px[0] = (pseudo_rng(&mut rng) & 255) as u8;
        px[1] = (pseudo_rng(&mut rng) & 255) as u8;
        px[2] = (pseudo_rng(&mut rng) & 255) as u8;
        px[3] = (pseudo_rng(&mut rng) % 256) as u8;
    }
    for &mode in &[
        BlendMode::Normal,
        BlendMode::Multiply,
        BlendMode::Add,
        BlendMode::Overlay,
        BlendMode::PinLight,
    ] {
        for &(t, ta) in &[(32i16, 65i16), (128, 65), (255, 0), (200, 256), (256, 65), (0, 0)] {
            for pixel_alpha in [false, true] {
                let layer_a = 210i16;
                let transform = yu_gfx::MaskTransform {
                    reverse: true,
                    flip_h: true,
                    flip_v: false,
                };
                let mut soft_dst = yu_render::soft::Surface {
                    width: dst_w,
                    height: dst_h,
                    rgba: base_dst.clone(),
                };
                draw_image(
                    &mut soft_dst,
                    ImageRef {
                        width: src_w,
                        height: src_h,
                        rgba: &src,
                    },
                    DrawImageStyle {
                        x: 4.0,
                        y: 1.0,
                        dest_width: 17.0,
                        dest_height: 8.0,
                        layer_a,
                        blend: mode,
                        filter: FilterMode::Point,
                        pixel_alpha,
                    },
                    Some(TransitionMask {
                        image: ImageRef {
                            width: mask_w,
                            height: mask_h,
                            rgba: &mask_rgba,
                        },
                        t,
                        ta,
                        layer_a,
                        transform,
                    }),
                );
                let left = 4i32;
                let top = 1i32;
                let width = 17i32;
                let height = 8i32;
                let clip_x0 = left.max(0);
                let clip_y0 = top.max(0);
                let clip_x1 = (left + width).min(i64::from(dst_w) as i32);
                let clip_y1 = (top + height).min(i64::from(dst_h) as i32);
                let mut flags = 32u32 | 64u32 | 512u32;
                if t > 0 && t < 256 {
                    flags |= 2u32;
                }
                if pixel_alpha {
                    flags |= 1;
                }
                let gpu_params = ExactParamsGpu {
                    dst_w,
                    dst_h,
                    src_tex_w: src_w,
                    src_tex_h: src_h,
                    mask_tex_w: mask_w,
                    mask_tex_h: mask_h,
                    clip_x0,
                    clip_y0,
                    clip_w: (clip_x1 - clip_x0) as u32,
                    clip_h: (clip_y1 - clip_y0) as u32,
                    layer_a: i32::from(layer_a),
                    mode_code: u32::from(mode.code()),
                    flags,
                    t: i32::from(t),
                    ta: i32::from(ta),
                    pad0: 0,
                    left: 4.0,
                    top: 1.0,
                    dest_w: 17.0,
                    dest_h: 8.0,
                    uv0: 0.0,
                    uv1: 0.0,
                    uv2: 1.0,
                    uv3: 1.0,
                };
                if t == 0 {
                    assert_eq!(soft_dst.rgba, base_dst, "t==0 with a mask skips the layer in soft");
                    comparisons += 1;
                    continue;
                }
                let gpu_out = gpu.run_case(ExactRunCall {
                    dst_rgba: &base_dst,
                    dst_w,
                    dst_h,
                    src_rgba: &src,
                    src_w,
                    src_h,
                    mask_rgba: Some(&mask_rgba),
                    mask_w,
                    mask_h,
                    params: &gpu_params,
                });
                if soft_dst.rgba != gpu_out {
                    mismatch_cases += 1;
                    if mismatch_cases <= 12 {
                        let first_diff = soft_dst
                            .rgba
                            .iter()
                            .zip(gpu_out.iter())
                            .enumerate()
                            .find(|(_, (a, b))| a != b)
                            .map(|(i, (a, b))| (i / 4, i % 4, a, b));
                        eprintln!("MASK MISMATCH mode={mode:?} t={t} ta={ta} pa={pixel_alpha}: first={first_diff:?}");
                    }
                }
                comparisons += 1;
            }
        }
    }

    assert_eq!(comparisons, 19 * 6 * 2 * 4 + 5 * 6 * 2);
    assert_eq!(
        mismatch_cases, 0,
        "{mismatch_cases}/{comparisons} cases mismatched (max abs diff {max_abs_diff})"
    );
}

struct ExactRunCall<'a> {
    dst_rgba: &'a [u8],
    dst_w: u32,
    dst_h: u32,
    src_rgba: &'a [u8],
    src_w: u32,
    src_h: u32,
    mask_rgba: Option<&'a [u8]>,
    mask_w: u32,
    mask_h: u32,
    params: &'a ExactParamsGpu,
}
