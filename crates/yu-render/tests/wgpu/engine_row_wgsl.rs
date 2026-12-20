#![cfg(feature = "backend-wgpu")]

use yu_gfx::surface::engine_row::MaskedRowParams;
use yu_gfx::surface::engine_row::MmxRowState;
use yu_gfx::surface::engine_row::UnmaskedRowParams;
use yu_gfx::surface::engine_row::blend_masked_engine_row;
use yu_gfx::surface::engine_row::blend_unmasked_engine_row;
use yu_gfx::surface::kernels::KernelBuild;

fn hex_bytes(text: &str) -> Vec<u8> {
    text.as_bytes()
        .chunks_exact(2)
        .map(|p| u8::from_str_radix(std::str::from_utf8(p).unwrap(), 16).unwrap())
        .collect()
}

struct GpuRunner {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    tbl_views: Vec<wgpu::TextureView>,
}

impl GpuRunner {
    fn new(wgsl: &str) -> Self {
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
        let parsed = naga::front::wgsl::parse_str(wgsl).unwrap_or_else(|e| {
            let msg = e.emit_to_string(wgsl);
            panic!("WGSL parse failed:\n{msg}");
        });
        if let Err(e) =
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&parsed)
        {
            panic!("WGSL validation failed: {}", e.emit_to_string(wgsl));
        }
        let scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("engine_row_test"),
            source: wgpu::ShaderSource::Wgsl(wgsl.into()),
        });
        if let Some(err) = pollster::block_on(scope.pop()) {
            let info = pollster::block_on(module.get_compilation_info());
            for m in &info.messages {
                eprintln!("compile msg {:?}: {}", m.location, m.message);
            }
            panic!("wgpu shader module error: {err:?}");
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
        let storage_ro = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Buffer {
                ty: wgpu::BufferBindingType::Storage { read_only: true },
                has_dynamic_offset: false,
                min_binding_size: None,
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
        let uint_tex = |binding| wgpu::BindGroupLayoutEntry {
            binding,
            visibility: wgpu::ShaderStages::COMPUTE,
            ty: wgpu::BindingType::Texture {
                sample_type: wgpu::TextureSampleType::Uint,
                view_dimension: wgpu::TextureViewDimension::D2,
                multisampled: false,
            },
            count: None,
        };
        let bgl = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("bgl"),
            entries: &[
                storage_ro(0),
                storage_ro(1),
                storage_rw(2),
                uint_tex(3),
                uint_tex(4),
                uint_tex(5),
                uint_tex(6),
                storage_ro(7),
            ],
        });
        let pl = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: None,
            bind_group_layouts: &[Some(&bgl)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: None,
            layout: Some(&pl),
            module: &module,
            entry_point: Some("main"),
            compilation_options: wgpu::PipelineCompilationOptions::default(),
            cache: None,
        });
        Self {
            device,
            queue,
            pipeline,
            tbl_views,
        }
    }

    fn run(&self, cases: &[[u32; 12]], src: &[u8], mask: &[u8], dst: &[u8]) -> Vec<u8> {
        let count = cases.len() as u64;
        let stride = 1024u64;
        let byte_len = count * stride;
        let mk_storage = |data: &[u8]| -> wgpu::Buffer {
            let b = self.device.create_buffer(&wgpu::BufferDescriptor {
                label: None,
                size: (data.len() as u64).max(16),
                usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::COPY_SRC,
                mapped_at_creation: false,
            });
            self.queue.write_buffer(&b, 0, data);
            b
        };
        let src_buf = mk_storage(src);
        let mask_buf = mk_storage(mask);
        let dst_buf = mk_storage(dst);
        let meta_bytes: Vec<u8> = cases
            .iter()
            .flat_map(|c| c.iter().flat_map(|w| w.to_le_bytes()))
            .collect();
        let meta_buf = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: meta_bytes.len().max(16) as u64,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        self.queue.write_buffer(&meta_buf, 0, &meta_bytes);
        let bgl = self.pipeline.get_bind_group_layout(0);
        let bg = self.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: None,
            layout: &bgl,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: src_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: mask_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: dst_buf.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 3,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[0]),
                },
                wgpu::BindGroupEntry {
                    binding: 4,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[1]),
                },
                wgpu::BindGroupEntry {
                    binding: 5,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[2]),
                },
                wgpu::BindGroupEntry {
                    binding: 6,
                    resource: wgpu::BindingResource::TextureView(&self.tbl_views[3]),
                },
                wgpu::BindGroupEntry {
                    binding: 7,
                    resource: meta_buf.as_entire_binding(),
                },
            ],
        });
        let mut enc = self
            .device
            .create_command_encoder(&wgpu::CommandEncoderDescriptor { label: None });
        {
            let mut pass = enc.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: None,
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.pipeline);
            pass.set_bind_group(0, &bg, &[]);
            pass.dispatch_workgroups(count as u32, 1, 1);
        }
        let readback = self.device.create_buffer(&wgpu::BufferDescriptor {
            label: None,
            size: byte_len,
            usage: wgpu::BufferUsages::MAP_READ | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        enc.copy_buffer_to_buffer(&dst_buf, 0, &readback, 0, byte_len);
        self.queue.submit(Some(enc.finish()));
        let slice = readback.slice(..);
        slice.map_async(wgpu::MapMode::Read, |_| ());
        self.device.poll(wgpu::PollType::wait_indefinitely()).unwrap();
        let out = slice.get_mapped_range().unwrap().to_vec();
        readback.unmap();
        out
    }
}

#[test]
fn wgsl_engine_row_matches_recorded_vectors_on_gpu() {
    if !yu_render::wgpu::gpu_adapter_available() {
        return;
    }
    let wgsl = format!(
        "{}\n{}\n{}",
        include_str!("engine_row_wgsl_test.wgsl"),
        include_str!("../../src/wgpu/shaders/engine_row_lib.wgsl"),
        include_str!("../../src/wgpu/shaders/engine_row_dispatch.wgsl")
    );
    let runner = GpuRunner::new(&wgsl);
    for (build, game_flag, file, raw) in [
        (
            KernelBuild::Sdk,
            0u32,
            "sdk",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../reverse/evidence/row_kernel_vectors.json"
            )),
        ),
        (
            KernelBuild::Game,
            1u32,
            "game",
            include_str!(concat!(
                env!("CARGO_MANIFEST_DIR"),
                "/../../reverse/evidence/row_kernel_vectors_game.json"
            )),
        ),
    ] {
        let root = yu_test_support::evidence::parse_json(raw);
        let mut cases_meta: Vec<[u32; 12]> = Vec::new();
        let mut src_all: Vec<u8> = Vec::new();
        let mut mask_all: Vec<u8> = Vec::new();
        let mut dst_all: Vec<u8> = Vec::new();
        let mut want_all: Vec<u8> = Vec::new();
        let mut rust_all: Vec<u8> = Vec::new();

        for case in root.get("unmasked").and_then(|v| v.as_array()).unwrap() {
            let job67 = case.get("job").and_then(|v| v.as_str()).unwrap() == "0x67";
            let mode = case.get("mode").and_then(|v| v.as_u64()).unwrap() as u32;
            let a = case.get("a").and_then(|v| v.as_u64()).unwrap() as i64 as i32;
            let offset = case.get("dst_offset").and_then(|v| v.as_u64()).unwrap() as usize;
            let ds = case.get("dst").and_then(|v| v.as_array()).unwrap();
            let ss = case.get("src").and_then(|v| v.as_array()).unwrap();
            let os = case.get("out").and_then(|v| v.as_array()).unwrap();
            let mut dbuf = vec![0u8; 1024];
            let mut sbuf = vec![0u8; 1024];
            let mbuf = vec![0u8; 1024];
            let mut wbuf = vec![0u8; 1024];
            let mut rust_dst = vec![0u8; 1024];
            let mut st = MmxRowState::default();
            let params = UnmaskedRowParams {
                mode_code: mode as u8,
                job67,
                layer_a: a,
                build,
            };
            let bc = ds[0].as_str().unwrap().len() / 2;
            assert!(bc <= 512);
            for r in 0..2 {
                let d = hex_bytes(ds[r].as_str().unwrap());
                let sv = hex_bytes(ss[r].as_str().unwrap());
                let w = hex_bytes(os[r].as_str().unwrap());
                let mut rd = d.clone();
                blend_unmasked_engine_row(&params, &mut rd, &sv, offset, &mut st);
                dbuf[r * 512..r * 512 + bc].copy_from_slice(&d);
                sbuf[r * 512..r * 512 + bc].copy_from_slice(&sv);
                wbuf[r * 512..r * 512 + bc].copy_from_slice(&w);
                rust_dst[r * 512..r * 512 + bc].copy_from_slice(&rd);
            }
            cases_meta.push([
                mode,
                u32::from(job67),
                a as u32,
                offset as u32,
                bc as u32,
                game_flag,
                0,
                0,
                0,
                0,
                0,
                0,
            ]);
            dst_all.extend_from_slice(&dbuf);
            src_all.extend_from_slice(&sbuf);
            mask_all.extend_from_slice(&mbuf);
            want_all.extend_from_slice(&wbuf);
            rust_all.extend_from_slice(&rust_dst);
        }
        for case in root.get("masked").and_then(|v| v.as_array()).unwrap() {
            let job68 = case.get("job").and_then(|v| v.as_str()).unwrap() == "0x68";
            let mode = case.get("mode").and_then(|v| v.as_u64()).unwrap() as u32;
            let a = case.get("a").and_then(|v| v.as_u64()).unwrap() as i64 as i32;
            let t = case.get("t").and_then(|v| v.as_u64()).unwrap() as i64 as i32;
            let ta = case.get("ta").and_then(|v| v.as_u64()).unwrap() as i64 as i32;
            let ds = case.get("dst").and_then(|v| v.as_array()).unwrap();
            let ss = case.get("src").and_then(|v| v.as_array()).unwrap();
            let ms = case.get("mask").and_then(|v| v.as_array()).unwrap();
            let os = case.get("out").and_then(|v| v.as_array()).unwrap();
            let bc = ds[0].as_str().unwrap().len() / 2;
            assert!(bc <= 512);
            let params = MaskedRowParams::new(t, ta, a, job68, mode as u8);
            let mut dbuf = vec![0u8; 1024];
            let mut sbuf = vec![0u8; 1024];
            let mut mbuf = vec![0u8; 1024];
            let mut wbuf = vec![0u8; 1024];
            let mut rust_dst = vec![0u8; 1024];
            let mut st = MmxRowState::default();
            for r in 0..2 {
                let d = hex_bytes(ds[r].as_str().unwrap());
                let sv = hex_bytes(ss[r].as_str().unwrap());
                let mv = hex_bytes(ms[r].as_str().unwrap());
                let w = hex_bytes(os[r].as_str().unwrap());
                let mut rd = d.clone();
                blend_masked_engine_row(&params, &mut rd, &sv, &mv, &mut st);
                dbuf[r * 512..r * 512 + bc].copy_from_slice(&d);
                sbuf[r * 512..r * 512 + bc].copy_from_slice(&sv);
                mbuf[r * 512..r * 512 + bc].copy_from_slice(&mv);
                wbuf[r * 512..r * 512 + bc].copy_from_slice(&w);
                rust_dst[r * 512..r * 512 + bc].copy_from_slice(&rd);
            }
            cases_meta.push([
                mode,
                0,
                a as u32,
                0,
                bc as u32,
                game_flag,
                1,
                u32::from(job68),
                t as u32,
                ta as u32,
                0,
                0,
            ]);
            dst_all.extend_from_slice(&dbuf);
            src_all.extend_from_slice(&sbuf);
            mask_all.extend_from_slice(&mbuf);
            want_all.extend_from_slice(&wbuf);
            rust_all.extend_from_slice(&rust_dst);
        }
        assert_eq!(cases_meta.len(), 13_680);
        let mut gpu_vs_rust_bad = 0usize;
        let mut rust_vs_want_bad = 0usize;
        for chunk in 0..(cases_meta.len() / 500) {
            let cs = chunk * 500;
            let ce = cs + 500;
            let got = runner.run(
                &cases_meta[cs..ce],
                &src_all[cs * 1024..ce * 1024],
                &mask_all[cs * 1024..ce * 1024],
                &dst_all[cs * 1024..ce * 1024],
            );
            for i in cs..ce {
                for r in 0..2 {
                    let at = (i - cs) * 1024 + r * 512;
                    let bc = cases_meta[i][4] as usize;
                    let g = &got[at..at + bc];
                    let rr = &rust_all[i * 1024 + r * 512..i * 1024 + r * 512 + bc];
                    let w = &want_all[i * 1024 + r * 512..i * 1024 + r * 512 + bc];
                    if g != rr {
                        gpu_vs_rust_bad += 1;
                        if gpu_vs_rust_bad <= 8 {
                            eprintln!(
                                "GPU!=Rust {file} case {i} r {r} meta={:?} got={g:02x?} rust={rr:02x?} want={w:02x?}",
                                cases_meta[i]
                            );
                        }
                    }
                    if rr != w {
                        rust_vs_want_bad += 1;
                    }
                }
            }
        }
        assert_eq!(rust_vs_want_bad, 0, "{file} Rust row kernel vs evidence");
        assert_eq!(gpu_vs_rust_bad, 0, "{file} WGSL row kernel vs Rust");
    }
}

#[test]
fn exact_compose_wgsl_parses_and_validates() {
    let wgsl = yu_render::wgpu::shaders::exact_compose_wgsl();
    let parsed = naga::front::wgsl::parse_str(wgsl).unwrap_or_else(|e| {
        panic!("exact_compose WGSL parse failed:\n{}", e.emit_to_string(wgsl));
    });
    naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&parsed)
        .unwrap_or_else(|e| panic!("exact_compose WGSL validation failed:\n{}", e.emit_to_string(wgsl)));
}
