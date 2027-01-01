#![cfg(feature = "backend-wgpu")]

use std::borrow::Cow;

use yu_gfx::FilterMode;
use yu_gfx::surface::Texture;
use yu_render::wgpu::GpuContext;
use yu_render::wgpu::readback::dump_texture;
use yu_shader::plan::Program;
use yu_test_support::soft::render::ImageRef;
use yu_test_support::soft::render::sample;

const WIDTH: u32 = 7;
const HEIGHT: u32 = 5;

fn pattern(width: u32, height: u32, alpha_base: u8) -> Vec<u8> {
    (0..width * height)
        .flat_map(|i| {
            let i = i as u8;
            [
                i.wrapping_mul(7),
                255 - i.wrapping_mul(3),
                i.wrapping_mul(11),
                alpha_base + i % 48,
            ]
        })
        .collect()
}

fn texture(ctx: &GpuContext, width: u32, height: u32, rgba: &[u8], render_target: bool) -> wgpu::Texture {
    let mut usage = wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_SRC;
    usage |= if render_target {
        wgpu::TextureUsages::RENDER_ATTACHMENT
    } else {
        wgpu::TextureUsages::COPY_DST
    };
    let texture = ctx.device.create_texture(&wgpu::TextureDescriptor {
        label: Some("parity texture"),
        size: wgpu::Extent3d {
            width,
            height,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage,
        view_formats: &[],
        texture_binding_view_dimension: None,
    });
    if !render_target {
        ctx.queue.write_texture(
            wgpu::TexelCopyTextureInfo {
                texture: &texture,
                mip_level: 0,
                origin: wgpu::Origin3d::ZERO,
                aspect: wgpu::TextureAspect::All,
            },
            rgba,
            wgpu::TexelCopyBufferLayout {
                offset: 0,
                bytes_per_row: Some(width * 4),
                rows_per_image: Some(height),
            },
            wgpu::Extent3d {
                width,
                height,
                depth_or_array_layers: 1,
            },
        );
    }
    texture
}

fn sampler(ctx: &GpuContext, filter: wgpu::FilterMode) -> wgpu::Sampler {
    ctx.device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("parity sampler"),
        mag_filter: filter,
        min_filter: filter,
        mipmap_filter: wgpu::MipmapFilterMode::Nearest,
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        address_mode_w: wgpu::AddressMode::ClampToEdge,
        ..Default::default()
    })
}

fn run(
    ctx: &GpuContext,
    program: Program,
    views: &[&wgpu::TextureView],
    sampler: Option<&wgpu::Sampler>,
    uniform: &[u8],
    dst: (u32, u32),
    vertices: u32,
) -> Vec<u8> {
    use wgpu::util::DeviceExt;

    let spec = yu_shader::plan::program_spec(program);
    let shader = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("parity shader"),
        source: wgpu::ShaderSource::Wgsl(Cow::Borrowed(spec.wgsl)),
    });
    let layouts: Vec<wgpu::BindGroupLayout> = (spec.groups)()
        .iter()
        .map(|entries| {
            ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
                label: Some("parity group layout"),
                entries,
            })
        })
        .collect();
    let group_layouts: Vec<Option<&wgpu::BindGroupLayout>> = layouts.iter().map(Some).collect();
    let layout = ctx.device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
        label: Some("parity pipeline layout"),
        bind_group_layouts: &group_layouts,
        immediate_size: 0,
    });
    let pipeline = ctx.device.create_render_pipeline(&wgpu::RenderPipelineDescriptor {
        multiview_mask: None,
        label: Some("parity pipeline"),
        layout: Some(&layout),
        vertex: wgpu::VertexState {
            module: &shader,
            entry_point: Some("vs_main"),
            compilation_options: Default::default(),
            buffers: &[],
        },
        primitive: Default::default(),
        depth_stencil: None,
        multisample: Default::default(),
        fragment: Some(wgpu::FragmentState {
            module: &shader,
            entry_point: Some("fs_main"),
            compilation_options: Default::default(),
            targets: &[Some(wgpu::ColorTargetState {
                format: wgpu::TextureFormat::Rgba8Unorm,
                blend: None,
                write_mask: wgpu::ColorWrites::ALL,
            })],
        }),
        cache: None,
    });
    let mut entries = Vec::new();
    let mut binding = 0;
    for view in views {
        entries.push(wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::TextureView(view),
        });
        binding += 1;
    }
    if let Some(sampler) = sampler {
        entries.push(wgpu::BindGroupEntry {
            binding,
            resource: wgpu::BindingResource::Sampler(sampler),
        });
        binding += 1;
    }
    let buffer;
    if !uniform.is_empty() {
        buffer = ctx.device.create_buffer_init(&wgpu::util::BufferInitDescriptor {
            label: Some("parity uniform"),
            contents: uniform,
            usage: wgpu::BufferUsages::UNIFORM,
        });
        entries.push(wgpu::BindGroupEntry {
            binding,
            resource: buffer.as_entire_binding(),
        });
    }
    let group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("parity bind group"),
        layout: &layouts[0],
        entries: &entries,
    });
    let target = texture(ctx, dst.0, dst.1, &[], true);
    let view = target.create_view(&Default::default());
    let mut encoder = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("parity encoder"),
    });
    {
        let mut pass = encoder.begin_render_pass(&wgpu::RenderPassDescriptor {
            multiview_mask: None,
            label: Some("parity pass"),
            color_attachments: &[Some(wgpu::RenderPassColorAttachment {
                view: &view,
                depth_slice: None,
                resolve_target: None,
                ops: wgpu::Operations {
                    load: wgpu::LoadOp::Clear(wgpu::Color::TRANSPARENT),
                    store: wgpu::StoreOp::Store,
                },
            })],
            depth_stencil_attachment: None,
            timestamp_writes: None,
            occlusion_query_set: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.draw(0..vertices, 0..1);
    }
    ctx.queue.submit(Some(encoder.finish()));
    dump_texture(ctx, &target, dst.0, dst.1).unwrap()
}

fn worst_channel_delta(a: &[u8], b: &[u8]) -> [u8; 4] {
    let mut worst = [0u8; 4];
    for (a, b) in a.chunks_exact(4).zip(b.chunks_exact(4)) {
        for c in 0..4 {
            worst[c] = worst[c].max(a[c].abs_diff(b[c]));
        }
    }
    worst
}

#[test]
fn composite_xor_and_and_match_the_bitwise_cpu_kernel() {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return;
    };
    let (lower_w, lower_h, upper_w, upper_h) = (5u32, 3u32, 4u32, 2u32);
    let lower = pattern(lower_w, lower_h, 160);
    let upper = pattern(upper_w, upper_h, 200);
    let lower_texture = texture(&ctx, lower_w, lower_h, &lower, false);
    let upper_texture = texture(&ctx, upper_w, upper_h, &upper, false);
    let lower_view = lower_texture.create_view(&Default::default());
    let upper_view = upper_texture.create_view(&Default::default());
    for (mode, xor) in [(1u32, true), (2, false)] {
        for (dx, dy) in [(-1i32, 1), (2, -1), (0, 0), (-3, -1)] {
            let mut expected = Texture {
                width: lower_w,
                height: lower_h,
                rgba: lower.clone(),
            };
            yu_gfx::surface::merge::apply_bitwise_at(
                &mut expected,
                &Texture {
                    width: upper_w,
                    height: upper_h,
                    rgba: upper.clone(),
                },
                xor,
                i64::from(dx),
                i64::from(dy),
            );
            let words = [mode, 256, 256, dx as u32, dy as u32, 0, 0, 0, 0, 0, 0, 0];
            let actual = run(
                &ctx,
                Program::Composite,
                &[&lower_view, &upper_view],
                None,
                bytemuck::cast_slice(&words),
                (lower_w, lower_h),
                3,
            );
            assert_eq!(actual, expected.rgba, "mode={mode} dx={dx} dy={dy}");
        }
    }
}

fn cpu_linear(src: &[u8], width: u32, height: u32, dst_width: u32, dst_height: u32) -> Vec<u8> {
    (0..dst_width * dst_height)
        .flat_map(|i| {
            sample(
                ImageRef {
                    width,
                    height,
                    rgba: src,
                },
                i % dst_width,
                i / dst_width,
                dst_width,
                dst_height,
                FilterMode::Linear,
            )
        })
        .collect()
}

#[test]
fn present_is_exact_at_1_to_1_and_within_gpu_filter_rounding_when_scaled() {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return;
    };
    let src = pattern(WIDTH, HEIGHT, 160);
    let texture = texture(&ctx, WIDTH, HEIGHT, &src, false);
    let view = texture.create_view(&Default::default());
    let linear = sampler(&ctx, wgpu::FilterMode::Linear);
    assert_eq!(
        run(&ctx, Program::Present, &[&view], Some(&linear), &[], (WIDTH, HEIGHT), 6),
        src,
        "present at 1:1 copies every source byte"
    );
    for (dst_width, dst_height) in [(13u32, 3u32), (4, 11), (2 * WIDTH, 2 * HEIGHT)] {
        let actual = run(
            &ctx,
            Program::Present,
            &[&view],
            Some(&linear),
            &[],
            (dst_width, dst_height),
            6,
        );
        let expected = cpu_linear(&src, WIDTH, HEIGHT, dst_width, dst_height);
        let worst = worst_channel_delta(&actual, &expected);
        assert!(
            worst.iter().all(|&delta| delta <= 1),
            "present {dst_width}x{dst_height}: per-channel delta {worst:?} exceeds one rounding step"
        );
    }
}

#[test]
fn scale_passes_copy_1_to_1_exactly_and_filter_when_scaled() {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return;
    };
    let src = pattern(WIDTH, HEIGHT, 160);
    let texture = texture(&ctx, WIDTH, HEIGHT, &src, false);
    let view = texture.create_view(&Default::default());
    let point = sampler(&ctx, wgpu::FilterMode::Nearest);
    for (program, param) in [
        (Program::ScalePsB, [1.25f32, 1.25]),
        (Program::ScalePsA, [2.0 / WIDTH as f32, 0.0]),
    ] {
        let uniform: Vec<u8> = [WIDTH as f32, HEIGHT as f32, param[0], param[1]]
            .into_iter()
            .flat_map(f32::to_ne_bytes)
            .collect();
        assert_eq!(
            run(&ctx, program, &[&view], Some(&point), &uniform, (WIDTH, HEIGHT), 6),
            src,
            "{program:?}: 1:1 copies every source byte"
        );
        for (dst_width, dst_height) in [(13u32, 3u32), (3, 11)] {
            let scaled = run(
                &ctx,
                program,
                &[&view],
                Some(&point),
                &uniform,
                (dst_width, dst_height),
                6,
            );
            let nearest: Vec<u8> = (0..dst_width * dst_height)
                .flat_map(|i| {
                    let x = i % dst_width * WIDTH / dst_width;
                    let y = i / dst_width * HEIGHT / dst_height;
                    let at = ((y * WIDTH + x) * 4) as usize;
                    let px: [u8; 4] = src[at..at + 4].try_into().unwrap();
                    px
                })
                .collect();
            assert_ne!(
                scaled, nearest,
                "{program:?} {dst_width}x{dst_height}: the pass filtered instead of copying"
            );
        }
    }
}
