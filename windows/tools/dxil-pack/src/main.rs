use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use naga::back::hlsl::BindTarget;
use naga::back::hlsl::Options;
use naga::back::hlsl::PipelineOptions;
use naga::back::hlsl::SamplerHeapBindTargets;
use naga::back::hlsl::ShaderModel;
use wgpu_types::BindingType;
use wgpu_types::BufferBindingType;
use wgpu_types::SamplerBindingType;
use wgpu_types::ShaderStages;
use wgpu_types::StorageTextureAccess;
use wgpu_types::TextureSampleType;
use wgpu_types::TextureViewDimension;

type BgEntries = Vec<(u32, ShaderStages, BindingType)>;

fn tex(b: u32, stages: ShaderStages) -> (u32, ShaderStages, BindingType) {
    (
        b,
        stages,
        BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: false },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
    )
}

fn tex_f(b: u32, stages: ShaderStages) -> (u32, ShaderStages, BindingType) {
    (
        b,
        stages,
        BindingType::Texture {
            sample_type: TextureSampleType::Float { filterable: true },
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
    )
}

fn tex_u(b: u32, stages: ShaderStages) -> (u32, ShaderStages, BindingType) {
    (
        b,
        stages,
        BindingType::Texture {
            sample_type: TextureSampleType::Uint,
            view_dimension: TextureViewDimension::D2,
            multisampled: false,
        },
    )
}

fn samp(b: u32, stages: ShaderStages) -> (u32, ShaderStages, BindingType) {
    (b, stages, BindingType::Sampler(SamplerBindingType::Filtering))
}

fn uni(b: u32, stages: ShaderStages) -> (u32, ShaderStages, BindingType) {
    (
        b,
        stages,
        BindingType::Buffer {
            ty: BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
    )
}

fn sto_tex(b: u32, stages: ShaderStages, access: StorageTextureAccess) -> (u32, ShaderStages, BindingType) {
    (
        b,
        stages,
        BindingType::StorageTexture {
            access,
            format: wgpu_types::TextureFormat::Rgba8Unorm,
            view_dimension: TextureViewDimension::D2,
        },
    )
}

fn bg_for(label: &str) -> BgEntries {
    let f = ShaderStages::FRAGMENT;
    let c = ShaderStages::COMPUTE;
    match label {
        "paint" => vec![uni(0, f)],
        "quad" | "present" => vec![tex_f(0, f), samp(1, f)],
        "lerp" | "merge" | "composite" => vec![tex(0, f), tex(1, f), uni(2, f)],
        "transform" => vec![tex(0, f), uni(1, f)],
        "resample" => {
            vec![
                tex(0, f),
                uni(1, f),
                (
                    2,
                    f,
                    BindingType::Buffer {
                        ty: BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ]
        }
        "transition" => vec![tex(0, f), tex(1, f), tex(2, f), tex(3, f), uni(4, f)],
        "transition_psc" | "transition_mask_normal" => {
            vec![tex_f(0, f), samp(1, f), tex_f(2, f), samp(3, f), uni(4, f)]
        }
        "scale_psb" | "scale_psa" => vec![tex_f(0, f), samp(1, f), uni(2, f)],
        "exact_compose" => vec![
            sto_tex(0, c, StorageTextureAccess::WriteOnly),
            tex(1, c),
            tex(2, c),
            uni(3, c),
            tex_u(4, c),
            tex_u(5, c),
            tex_u(6, c),
            tex_u(7, c),
            tex(8, c),
        ],
        "text_glyph" => vec![
            sto_tex(0, c, StorageTextureAccess::ReadWrite),
            tex_u(1, c),
            (
                2,
                c,
                BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only: true },
                    has_dynamic_offset: false,
                    min_binding_size: None,
                },
            ),
            uni(3, c),
        ],
        _ => panic!("unknown bg layout for {label}"),
    }
}

fn hlsl_options(label: &str) -> Options {
    let entries = bg_for(label);
    let mut binding_map = naga::back::hlsl::BindingMap::default();
    let mut sampler_buffer_binding_map = naga::back::hlsl::SamplerIndexBufferBindingMap::default();
    let mut cbv: u32 = 0;
    let mut srv: u32 = 0;
    let mut uav: u32 = 0;

    for (binding, _vis, ty) in &entries {
        match ty {
            BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                ..
            } => {
                binding_map.insert(
                    naga::ResourceBinding {
                        group: 0,
                        binding: *binding,
                    },
                    BindTarget {
                        space: 0,
                        register: cbv,
                        binding_array_size: None,
                        dynamic_storage_buffer_offsets_index: None,
                        restrict_indexing: false,
                    },
                );
                cbv += 1;
            }
            BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only },
                ..
            } => {
                if *read_only {
                    binding_map.insert(
                        naga::ResourceBinding {
                            group: 0,
                            binding: *binding,
                        },
                        BindTarget {
                            space: 0,
                            register: srv,
                            binding_array_size: None,
                            dynamic_storage_buffer_offsets_index: None,
                            restrict_indexing: false,
                        },
                    );
                    srv += 1;
                } else {
                    binding_map.insert(
                        naga::ResourceBinding {
                            group: 0,
                            binding: *binding,
                        },
                        BindTarget {
                            space: 0,
                            register: uav,
                            binding_array_size: None,
                            dynamic_storage_buffer_offsets_index: None,
                            restrict_indexing: false,
                        },
                    );
                    uav += 1;
                }
            }
            BindingType::Texture { .. } => {
                binding_map.insert(
                    naga::ResourceBinding {
                        group: 0,
                        binding: *binding,
                    },
                    BindTarget {
                        space: 0,
                        register: srv,
                        binding_array_size: None,
                        dynamic_storage_buffer_offsets_index: None,
                        restrict_indexing: false,
                    },
                );
                srv += 1;
            }
            BindingType::StorageTexture { access, .. } => {
                let register = match access {
                    StorageTextureAccess::ReadOnly => {
                        let r = srv;
                        srv += 1;
                        r
                    }
                    _ => {
                        let r = uav;
                        uav += 1;
                        r
                    }
                };
                binding_map.insert(
                    naga::ResourceBinding {
                        group: 0,
                        binding: *binding,
                    },
                    BindTarget {
                        space: 0,
                        register,
                        binding_array_size: None,
                        dynamic_storage_buffer_offsets_index: None,
                        restrict_indexing: false,
                    },
                );
            }
            BindingType::Sampler(_) | BindingType::ExternalTexture | BindingType::AccelerationStructure { .. } => {}
        }
    }

    let mut sampler_index = 0u32;
    for (binding, _, ty) in &entries {
        if matches!(ty, BindingType::Sampler(_)) {
            binding_map.insert(
                naga::ResourceBinding {
                    group: 0,
                    binding: *binding,
                },
                BindTarget {
                    space: 255,
                    register: sampler_index,
                    binding_array_size: None,
                    dynamic_storage_buffer_offsets_index: None,
                    restrict_indexing: false,
                },
            );
            sampler_index += 1;
        }
    }
    if sampler_index != 0 {
        sampler_buffer_binding_map.insert(
            naga::back::hlsl::SamplerIndexBufferKey { group: 0 },
            BindTarget {
                space: 0,
                register: srv,
                binding_array_size: None,
                dynamic_storage_buffer_offsets_index: None,
                restrict_indexing: false,
            },
        );
    }

    Options {
        shader_model: ShaderModel::V6_0,
        binding_map,
        fake_missing_bindings: false,
        special_constants_binding: Some(BindTarget {
            space: 0,
            register: cbv,
            binding_array_size: None,
            dynamic_storage_buffer_offsets_index: None,
            restrict_indexing: false,
        }),
        immediates_target: None,
        sampler_heap_target: SamplerHeapBindTargets {
            standard_samplers: BindTarget {
                space: 0,
                register: 0,
                binding_array_size: None,
                dynamic_storage_buffer_offsets_index: None,
                restrict_indexing: false,
            },
            comparison_samplers: BindTarget {
                space: 0,
                register: 2048,
                binding_array_size: None,
                dynamic_storage_buffer_offsets_index: None,
                restrict_indexing: false,
            },
        },
        sampler_buffer_binding_map,
        dynamic_storage_buffer_offsets_targets: Default::default(),
        external_texture_binding_map: Default::default(),
        zero_initialize_workgroup_memory: true,
        restrict_indexing: true,
        force_loop_bounding: true,
        task_dispatch_limits: None,
        mesh_shader_primitive_indices_clamp: true,
        ray_query_initialization_tracking: true,
    }
}

fn fnv1a_hex(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

struct ShaderSource {
    label: &'static str,
    wgsl: String,
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let shader_dir = PathBuf::from(args.next().expect("usage: dxil-pack <shader-dir> <out-dir>"));
    let out_dir = PathBuf::from(args.next().expect("missing out-dir"));
    fs::create_dir_all(&out_dir).expect("create out-dir");
    for entry in fs::read_dir(&out_dir).expect("list out-dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_some_and(|ext| ext == "entries" || ext == "dxil") {
            let _ = fs::remove_file(path);
        }
    }

    let read_wgsl = |name: &str| {
        fs::read_to_string(shader_dir.join(name))
            .unwrap_or_else(|e| panic!("read {name} from {}: {e}", shader_dir.display()))
    };
    let exact_compose = format!(
        "{}\n{}\n{}\n",
        read_wgsl("exact_compose_head.wgsl"),
        read_wgsl("exact_qword_kernels.wgsl"),
        read_wgsl("exact_compose_tail.wgsl")
    );

    let sources = [
        ShaderSource {
            label: "paint",
            wgsl: read_wgsl("paint.wgsl"),
        },
        ShaderSource {
            label: "lerp",
            wgsl: read_wgsl("lerp.wgsl"),
        },
        ShaderSource {
            label: "merge",
            wgsl: read_wgsl("merge.wgsl"),
        },
        ShaderSource {
            label: "composite",
            wgsl: read_wgsl("composite.wgsl"),
        },
        ShaderSource {
            label: "transform",
            wgsl: read_wgsl("transform.wgsl"),
        },
        ShaderSource {
            label: "resample",
            wgsl: read_wgsl("resample.wgsl"),
        },
        ShaderSource {
            label: "transition",
            wgsl: read_wgsl("transition.wgsl"),
        },
        ShaderSource {
            label: "scale_psb",
            wgsl: read_wgsl("scale_psb.wgsl"),
        },
        ShaderSource {
            label: "scale_psa",
            wgsl: read_wgsl("scale_psa.wgsl"),
        },
        ShaderSource {
            label: "exact_compose",
            wgsl: exact_compose,
        },
        ShaderSource {
            label: "present",
            wgsl: read_wgsl("present.wgsl"),
        },
    ];

    let hlsl_dir = out_dir.join("hlsl");
    let _ = fs::remove_dir_all(&hlsl_dir);
    fs::create_dir_all(&hlsl_dir).expect("create hlsl dir");

    let mut manifest = String::new();
    let mut written = BTreeSet::new();

    for src in &sources {
        if src.wgsl.trim().is_empty() {
            panic!("empty WGSL source for {}", src.label);
        }
        let key = fnv1a_hex(&src.wgsl);
        let entries = compile_module(&key, src, None, &hlsl_dir, &out_dir, &mut manifest, &mut written);
        fs::write(out_dir.join(format!("{key}.entries")), entries.join("\n") + "\n").expect("write entries");
    }

    let quad_wgsl = read_wgsl("quad.wgsl");
    let quad_key = fnv1a_hex(&quad_wgsl);
    let quad_src = ShaderSource {
        label: "quad",
        wgsl: quad_wgsl,
    };
    for src_mode in [0u32, 1, 2] {
        for opaque_tex in [false, true] {
            let constants = [
                ("SRC_MODE", f64::from(src_mode)),
                ("OPAQUE_TEX", if opaque_tex { 1.0 } else { 0.0 }),
            ];
            let stem = format!("{quad_key}_src{src_mode}_op{}", u8::from(opaque_tex));
            let entries = compile_module(
                &stem,
                &quad_src,
                Some(&constants),
                &hlsl_dir,
                &out_dir,
                &mut manifest,
                &mut written,
            );
            fs::write(out_dir.join(format!("{stem}.entries")), entries.join("\n") + "\n").expect("write quad entries");
        }
    }

    fs::write(out_dir.join("build-list.txt"), &manifest).expect("write build list");
    println!(
        "dxil-pack: wrote {} HLSL entry points into {}",
        manifest.lines().count(),
        hlsl_dir.display()
    );
}

fn compile_module(
    stem: &str,
    src: &ShaderSource,
    constants: Option<&[(&str, f64)]>,
    hlsl_dir: &Path,
    out_dir: &Path,
    manifest: &mut String,
    written: &mut BTreeSet<String>,
) -> Vec<String> {
    let module = naga::front::wgsl::parse_str(&src.wgsl).expect("parse WGSL");
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("validate WGSL");

    let mut names = Vec::new();
    let mut seen_ep = BTreeSet::new();
    for ep in &module.entry_points {
        if !seen_ep.insert((ep.stage, ep.name.clone())) {
            continue;
        }
        let (m, _mi) = if let Some(consts) = constants {
            let map: naga::back::PipelineConstants =
                consts.iter().map(|(name, value)| (name.to_string(), *value)).collect();
            let (cm, ci) = naga::back::pipeline_constants::process_overrides(
                &module,
                &info,
                Some((ep.stage, ep.name.as_str())),
                &map,
            )
            .expect("process overrides");
            (cm.into_owned(), ci.into_owned())
        } else {
            (module.clone(), info.clone())
        };
        let mi_owned =
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&m)
                .expect("validate processed module");

        let options = hlsl_options(src.label);
        let pipeline_options = PipelineOptions {
            entry_point: Some((ep.stage, ep.name.clone())),
            multisampled: false,
        };
        let frag_ep = if ep.stage == naga::ShaderStage::Vertex {
            module
                .entry_points
                .iter()
                .find(|e| e.stage == naga::ShaderStage::Fragment)
                .and_then(|e| naga::back::hlsl::FragmentEntryPoint::new(&m, e.name.as_str()))
        } else {
            None
        };

        let mut source = String::new();
        let mut writer = naga::back::hlsl::Writer::new(&mut source, &options, &pipeline_options);
        let mut refl = writer.write(&m, &mi_owned, frag_ep.as_ref()).expect("HLSL write");
        let hlsl_entry = refl
            .entry_point_names
            .pop()
            .expect("one entry point name")
            .expect("entry point name ok");

        let file_id = format!("{stem}.{}", ep.name);
        let hlsl_path = hlsl_dir.join(format!("{file_id}.hlsl"));
        if written.insert(file_id.clone()) {
            fs::write(&hlsl_path, &source).expect("write hlsl");
            let profile = match ep.stage {
                naga::ShaderStage::Vertex => "vs_6_0",
                naga::ShaderStage::Fragment => "ps_6_0",
                naga::ShaderStage::Compute => "cs_6_0",
                _ => continue,
            };
            let rel = hlsl_path
                .strip_prefix(out_dir)
                .unwrap()
                .to_string_lossy()
                .replace('\\', "/");
            manifest.push_str(&format!("{rel}\t{hlsl_entry}\t{profile}\t{file_id}\n"));
        }
        let wg = ep.workgroup_size;
        names.push(format!("{} {} {} {}", ep.name, wg[0], wg[1], wg[2]));
    }
    names
}
