use std::time::Duration;

use yu_diag::Severity;
use yu_render::core::Surface;
use yu_render::wgpu::readback::ReadbackCache;
use yu_render::wgpu::readback::trim_bounds_with;

const SPIN_WGSL: &str = r#"
@group(0) @binding(0) var<storage, read_write> sink: array<u32>;

@compute @workgroup_size(64)
fn spin(@builtin(local_invocation_id) id: vec3<u32>) {
    var x: u32 = id.x + 1u;
    for (var i: u32 = 0u; i < 20_000_000u; i++) {
        x = x * 747796405u + 2891336453u;
    }
    if (x == 1u) {
        sink[0] = x;
    }
}
"#;

fn spin_shader(ctx: &yu_render::wgpu::GpuContext) -> wgpu::CommandBuffer {
    let sink = ctx.device.create_buffer(&wgpu::BufferDescriptor {
        label: Some("readback busy sink"),
        size: 4,
        usage: wgpu::BufferUsages::STORAGE,
        mapped_at_creation: false,
    });
    let module = ctx.device.create_shader_module(wgpu::ShaderModuleDescriptor {
        label: Some("readback busy spin"),
        source: wgpu::ShaderSource::Wgsl(SPIN_WGSL.into()),
    });
    let layout = ctx.device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
        label: Some("readback busy layout"),
        entries: &[wgpu::BindGroupLayoutEntry {
            binding: 0,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: false },
                has_dynamic_offset: false,
                min_binding_size: None,
            },
            count: None,
        }],
    });
    let group = ctx.device.create_bind_group(&wgpu::BindGroupDescriptor {
        label: Some("readback busy group"),
        layout: &layout,
        entries: &[wgpu::BindGroupEntry {
            binding: 0,
            resource: sink.as_entire_binding(),
        }],
    });
    let pipeline = ctx.device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
        label: Some("readback busy pipeline"),
        layout: None,
        module: &module,
        entry_point: None,
        compilation_options: Default::default(),
        cache: None,
    });
    let mut busy = ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
        label: Some("readback busy"),
    });
    {
        let mut pass = busy.begin_compute_pass(&wgpu::ComputePassDescriptor {
            label: Some("readback busy pass"),
            timestamp_writes: None,
        });
        pass.set_pipeline(&pipeline);
        pass.set_bind_group(0, &group, &[]);
        pass.dispatch_workgroups(1, 1, 1);
    }
    busy.finish()
}

#[test]
fn blocking_readback_gives_up_after_its_timeout() {
    let Some(ctx) = crate::support::test_gpu_context() else {
        return;
    };
    let descriptor = wgpu::TextureDescriptor {
        label: Some("readback busy texture"),
        size: wgpu::Extent3d {
            width: 4,
            height: 4,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::Rgba8Unorm,
        usage: wgpu::TextureUsages::COPY_SRC | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
        texture_binding_view_dimension: None,
    };
    let a = ctx.device.create_texture(&descriptor);
    // The spin loop outlives a zero-timeout poll on every backend and stays under the default
    // timeout on lavapipe, where one workgroup runs on one CPU thread.
    ctx.submit(Some(spin_shader(&ctx)));
    let encoder = || {
        ctx.device.create_command_encoder(&wgpu::CommandEncoderDescriptor {
            label: Some("readback probe"),
        })
    };
    let mut cache = ReadbackCache::new();
    cache.set_wait_timeout(Duration::ZERO);
    let err = cache
        .read_blocking(&ctx, &a, 4, 4, encoder())
        .expect_err("a busy GPU outlives a zero timeout");
    assert_eq!(err.severity, Severity::Recoverable);
    assert_eq!(err.code, "platform.gpu.readback");
    let surface = ReadbackCache::new()
        .read_blocking(&ctx, &a, 4, 4, encoder())
        .expect("the default timeout covers the workload");
    assert_eq!((surface.width, surface.height, surface.rgba.len()), (4, 4, 64));
}

#[test]
fn row_layout_pads_to_256() {
    let (padded, size) = ReadbackCache::row_layout(100, 10).expect("layout");
    assert_eq!(padded, 512);
    assert_eq!(size, 5120);
}

fn opaque_rect(width: u32, height: u32, rect: (u32, u32, u32, u32)) -> Vec<u8> {
    let mut rgba = vec![0u8; (width as usize) * (height as usize) * 4];
    let (x0, y0, x1, y1) = rect;
    for y in y0..=y1 {
        for x in x0..=x1 {
            rgba[((y as usize) * (width as usize) + x as usize) * 4 + 3] = 255;
        }
    }
    rgba
}

fn trim_of(width: u32, height: u32, rgba: &[u8], mask: i64) -> Option<(u32, u32, u32, u32)> {
    trim_bounds_with(width, height, mask, |x, y, w, h| {
        let mut out = Vec::with_capacity((w as usize) * (h as usize) * 4);
        for row in y..y + h {
            let start = ((row as usize) * (width as usize) + x as usize) * 4;
            out.extend_from_slice(&rgba[start..start + (w as usize) * 4]);
        }
        Ok(Surface {
            width: w,
            height: h,
            rgba: out,
        })
    })
    .expect("trim")
}

#[test]
fn banded_trim_matches_alpha_bounds() {
    let rgba = opaque_rect(10, 9, (3, 2, 6, 5));
    assert_eq!(trim_of(10, 9, &rgba, 15), Some((3, 2, 6, 5)));

    assert_eq!(trim_of(10, 9, &rgba, 8), Some((0, 2, 9, 8)));

    assert_eq!(trim_of(10, 9, &rgba, 1), Some((0, 0, 6, 8)));

    let empty = vec![0u8; 10 * 9 * 4];
    assert_eq!(trim_of(10, 9, &empty, 15), None);

    let full = opaque_rect(10, 9, (0, 0, 9, 8));
    assert_eq!(trim_of(10, 9, &full, 15), Some((0, 0, 9, 8)));
}

#[test]
fn banded_trim_crosses_multiple_bands() {
    let rgba = opaque_rect(200, 200, (70, 80, 129, 139));
    assert_eq!(trim_of(200, 200, &rgba, 15), Some((70, 80, 129, 139)));
}
