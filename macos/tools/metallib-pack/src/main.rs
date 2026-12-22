use std::fs;
use std::path::Path;
use std::path::PathBuf;
use std::process::Command;

use wgpu_types::ShaderStages as S;

fn fnv1a_hex(text: &str) -> String {
    let mut hash: u64 = 0xcbf29ce484222325;
    for byte in text.as_bytes() {
        hash ^= u64::from(*byte);
        hash = hash.wrapping_mul(0x100000001b3);
    }
    format!("{hash:016x}")
}

type BgEntries = Vec<(u32, wgpu_types::ShaderStages, wgpu_types::BindingType)>;

fn tex(b: u32, stages: wgpu_types::ShaderStages) -> (u32, wgpu_types::ShaderStages, wgpu_types::BindingType) {
    (
        b,
        stages,
        wgpu_types::BindingType::Texture {
            sample_type: wgpu_types::TextureSampleType::Float { filterable: false },
            view_dimension: wgpu_types::TextureViewDimension::D2,
            multisampled: false,
        },
    )
}
fn samp(b: u32, stages: wgpu_types::ShaderStages) -> (u32, wgpu_types::ShaderStages, wgpu_types::BindingType) {
    (
        b,
        stages,
        wgpu_types::BindingType::Sampler(wgpu_types::SamplerBindingType::Filtering),
    )
}
fn uni(b: u32, stages: wgpu_types::ShaderStages) -> (u32, wgpu_types::ShaderStages, wgpu_types::BindingType) {
    (
        b,
        stages,
        wgpu_types::BindingType::Buffer {
            ty: wgpu_types::BufferBindingType::Uniform,
            has_dynamic_offset: false,
            min_binding_size: None,
        },
    )
}

fn bg_for(label: &str) -> BgEntries {
    let f = S::FRAGMENT;
    let c = S::COMPUTE;
    match label {
        "paint" => vec![uni(0, f)],
        "quad" => vec![
            (
                0,
                f,
                wgpu_types::BindingType::Texture {
                    sample_type: wgpu_types::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu_types::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            samp(1, f),
        ],
        "lerp" => vec![tex(0, f), tex(1, f), uni(2, f)],
        "merge" => vec![tex(0, f), tex(1, f), uni(2, f)],
        "composite" => vec![tex(0, f), tex(1, f), uni(2, f)],
        "transform" => vec![tex(0, f), uni(1, f)],
        "resample" => {
            vec![
                tex(0, f),
                uni(1, f),
                (
                    2,
                    f,
                    wgpu_types::BindingType::Buffer {
                        ty: wgpu_types::BufferBindingType::Storage { read_only: true },
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                ),
            ]
        }
        "transition" => vec![tex(0, f), tex(1, f), tex(2, f), tex(3, f), uni(4, f)],
        "scale_psb" | "scale_psa" => vec![
            (
                0,
                f,
                wgpu_types::BindingType::Texture {
                    sample_type: wgpu_types::TextureSampleType::Float { filterable: true },
                    view_dimension: wgpu_types::TextureViewDimension::D2,
                    multisampled: false,
                },
            ),
            samp(1, f),
            uni(2, f),
        ],
        "exact_compose" => {
            let tu = |b| {
                (
                    b,
                    c,
                    wgpu_types::BindingType::Texture {
                        sample_type: wgpu_types::TextureSampleType::Uint,
                        view_dimension: wgpu_types::TextureViewDimension::D2,
                        multisampled: false,
                    },
                )
            };
            vec![
                (
                    0,
                    c,
                    wgpu_types::BindingType::StorageTexture {
                        access: wgpu_types::StorageTextureAccess::WriteOnly,
                        format: wgpu_types::TextureFormat::Rgba8Unorm,
                        view_dimension: wgpu_types::TextureViewDimension::D2,
                    },
                ),
                tex(1, c),
                tex(2, c),
                uni(3, c),
                tu(4),
                tu(5),
                tu(6),
                tu(7),
                tex(8, c),
            ]
        }
        _ => panic!("unknown bg layout for {label}"),
    }
}

fn entry_point_resources(label: &str, stage: naga::ShaderStage) -> naga::back::msl::EntryPointResources {
    let wstage = match stage {
        naga::ShaderStage::Vertex => S::VERTEX,
        naga::ShaderStage::Fragment => S::FRAGMENT,
        naga::ShaderStage::Compute => S::COMPUTE,
        _ => panic!("unsupported stage"),
    };
    let entries = bg_for(label);
    let mut buffers: u8 = 0;
    let mut textures: u8 = 0;
    let mut samplers: u8 = 0;
    let mut need_sizes = false;
    let mut resources = naga::back::msl::BindingMap::default();
    for (binding, vis, ty) in entries {
        if !vis.contains(wstage) {
            continue;
        }
        let mut target = naga::back::msl::BindTarget::default();
        match ty {
            wgpu_types::BindingType::Buffer { ty, .. } => {
                target.buffer = Some(buffers);
                buffers += 1;
                if let wgpu_types::BufferBindingType::Storage { read_only } = ty {
                    target.mutable = !read_only;
                    need_sizes = true;
                }
            }
            wgpu_types::BindingType::Sampler(_) => {
                target.sampler = Some(naga::back::msl::BindSamplerTarget::Resource(samplers));
                samplers += 1;
            }
            wgpu_types::BindingType::Texture { .. } => {
                target.texture = Some(textures);
                textures += 1;
            }
            wgpu_types::BindingType::StorageTexture { access, .. } => {
                target.texture = Some(textures);
                textures += 1;
                target.mutable = match access {
                    wgpu_types::StorageTextureAccess::ReadOnly => false,
                    _ => true,
                };
            }
            _ => panic!("unsupported binding type"),
        }
        resources.insert(naga::ResourceBinding { group: 0, binding }, target);
    }
    let sizes_buffer = if need_sizes || stage == naga::ShaderStage::Vertex {
        Some(buffers)
    } else {
        None
    };
    naga::back::msl::EntryPointResources {
        sizes_buffer,
        resources,
        immediates_buffer: None,
    }
}

struct ShaderSource {
    label: &'static str,
    wgsl: String,
    vertex_buffers: bool,
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let shader_dir = PathBuf::from(args.next().expect("usage: metallib-pack <shader-dir> <out-dir>"));
    let out_dir = PathBuf::from(args.next().expect("missing out-dir"));
    fs::create_dir_all(&out_dir).expect("create out-dir");

    let read_wgsl =
        |name: &str| fs::read_to_string(shader_dir.join(name)).unwrap_or_else(|e| panic!("read {name}: {e}"));
    let exact_compose = format!(
        "{}\n{}\n{}\n",
        read_wgsl("exact_compose_head.wgsl"),
        read_wgsl("exact_qword_kernels.wgsl"),
        read_wgsl("exact_compose_tail.wgsl")
    );

    let sources = vec![
        ShaderSource {
            label: "paint",
            wgsl: read_wgsl("paint.wgsl"),
            vertex_buffers: true,
        },
        ShaderSource {
            label: "lerp",
            wgsl: read_wgsl("lerp.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "merge",
            wgsl: read_wgsl("merge.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "composite",
            wgsl: read_wgsl("composite.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "transform",
            wgsl: read_wgsl("transform.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "resample",
            wgsl: read_wgsl("resample.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "transition",
            wgsl: read_wgsl("transition.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "scale_psb",
            wgsl: read_wgsl("scale_psb.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "scale_psa",
            wgsl: read_wgsl("scale_psa.wgsl"),
            vertex_buffers: false,
        },
        ShaderSource {
            label: "exact_compose",
            wgsl: exact_compose,
            vertex_buffers: false,
        },
    ];

    let tmp_dir = out_dir.join(".build");
    let _ = fs::remove_dir_all(&tmp_dir);
    fs::create_dir_all(&tmp_dir).expect("create tmp_dir");

    let mut built_count = 0usize;
    for src in &sources {
        let key = fnv1a_hex(&src.wgsl);
        let entries = compile_module(&key, src, &out_dir.join(&key), &tmp_dir, &out_dir);
        fs::write(out_dir.join(format!("{key}.entries")), entries.join("\n") + "\n").expect("write entries");
        built_count += entries.len();
    }

    let quad_wgsl = read_wgsl("quad.wgsl");
    let quad_key = fnv1a_hex(&quad_wgsl);
    for src_mode in [0u32, 1, 2] {
        for opaque_tex in [false, true] {
            let constants = [
                ("SRC_MODE", f64::from(src_mode)),
                ("OPAQUE_TEX", if opaque_tex { 1.0 } else { 0.0 }),
            ];
            let name = format!("{quad_key}_src{src_mode}_op{}", u8::from(opaque_tex));
            let quad_src = ShaderSource {
                label: "quad",
                wgsl: quad_wgsl.clone(),
                vertex_buffers: true,
            };
            let entries = compile_module_with_constants(&name, &quad_src, Some(&constants), &tmp_dir, &out_dir);
            fs::write(out_dir.join(format!("{name}.entries")), entries.join("\n") + "\n").expect("write quad entries");
            built_count += entries.len();
        }
    }

    fs::remove_dir_all(&tmp_dir).expect("clean tmp_dir");
    println!(
        "metallib-pack: wrote {} precompiled metallib modules into {}",
        built_count,
        out_dir.display()
    );
}

fn compile_module(stem: &str, src: &ShaderSource, _out_lib: &Path, tmp_dir: &Path, out_dir: &Path) -> Vec<String> {
    compile_module_with_constants(stem, src, None, tmp_dir, out_dir)
}

fn compile_module_with_constants(
    stem: &str,
    src: &ShaderSource,
    constants: Option<&[(&str, f64)]>,
    tmp_dir: &Path,
    out_dir: &Path,
) -> Vec<String> {
    let module = naga::front::wgsl::parse_str(&src.wgsl).expect("parse WGSL");
    let info = naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
        .validate(&module)
        .expect("validate WGSL");

    let vertex_mappings = if src.vertex_buffers {
        vec![naga::back::msl::VertexBufferMapping {
            id: 30,
            stride: 20,
            step_mode: naga::back::msl::VertexBufferStepMode::ByVertex,
            attributes: vec![
                naga::back::msl::AttributeMapping {
                    shader_location: 0,
                    offset: 0,
                    format: naga_types::VertexFormat::Float32x2,
                },
                naga::back::msl::AttributeMapping {
                    shader_location: 1,
                    offset: 8,
                    format: naga_types::VertexFormat::Float32x2,
                },
                naga::back::msl::AttributeMapping {
                    shader_location: 2,
                    offset: 16,
                    format: naga_types::VertexFormat::Float32,
                },
            ],
        }]
    } else {
        Vec::new()
    };

    let mut names = Vec::new();
    for ep in &module.entry_points {
        let (m, _unused) = if let Some(consts) = constants {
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

        let mut per_entry_map = naga::back::msl::EntryPointResourceMap::new();
        per_entry_map.insert(ep.name.clone(), entry_point_resources(src.label, ep.stage));
        let options = naga::back::msl::Options {
            lang_version: (2, 4),
            fake_missing_bindings: false,
            per_entry_point_map: per_entry_map,
            ..Default::default()
        };
        let pipeline_options = naga::back::msl::PipelineOptions {
            entry_point: Some((ep.stage, ep.name.clone())),
            allow_and_force_point_size: false,
            vertex_pulling_transform: false,
            vertex_buffer_mappings: if ep.stage == naga::ShaderStage::Vertex {
                vertex_mappings.clone()
            } else {
                Vec::new()
            },
            binding_array_length_map: Default::default(),
        };
        let (source, tinfo) = naga::back::msl::write_string(&m, &mi_owned, &options, &pipeline_options)
            .unwrap_or_else(|e| panic!("MSL write {}:{}: {e:?}", src.label, ep.name));
        let ep_msl_name = tinfo.entry_point_names[0]
            .as_ref()
            .expect("translated entry name")
            .clone();

        let metal_path = tmp_dir.join(format!("{stem}.{ep_msl_name}.metal"));
        let air_path = tmp_dir.join(format!("{stem}.{ep_msl_name}.air"));
        let lib_path = out_dir.join(format!("{stem}.{ep_msl_name}.metallib"));
        fs::write(&metal_path, &source).expect("write metal source");

        let st1 = Command::new("xcrun")
            .args(["-sdk", "macosx", "metal", "-c"])
            .arg(&metal_path)
            .arg("-o")
            .arg(&air_path)
            .status()
            .expect("run metal");
        assert!(st1.success(), "metal -c failed for {}", metal_path.display());
        let st2 = Command::new("xcrun")
            .args(["-sdk", "macosx", "metallib"])
            .arg(&air_path)
            .arg("-o")
            .arg(&lib_path)
            .status()
            .expect("run metallib");
        assert!(st2.success(), "metallib failed for {}", lib_path.display());
        let wg = ep.workgroup_size;
        names.push(format!("{} {} {} {}", ep_msl_name, wg[0], wg[1], wg[2]));
    }
    names
}
