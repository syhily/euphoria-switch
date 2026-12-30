use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::fs;
use std::path::Path;
use std::path::PathBuf;

use naga::back::hlsl::BindTarget;
use naga::back::hlsl::Options;
use naga::back::hlsl::PipelineOptions;
use naga::back::hlsl::SamplerHeapBindTargets;
use naga::back::hlsl::ShaderModel;
use wgpu_types::BindGroupLayoutEntry;
use wgpu_types::BindingType;
use wgpu_types::BufferBindingType;
use wgpu_types::StorageTextureAccess;
use yu_shader::plan;
use yu_shader::plan::StageVariant;

fn target(space: u8, register: u32) -> BindTarget {
    BindTarget {
        space,
        register,
        binding_array_size: None,
        dynamic_storage_buffer_offsets_index: None,
        restrict_indexing: false,
    }
}

fn hlsl_options(groups: &[Vec<BindGroupLayoutEntry>]) -> Options {
    let mut binding_map = BTreeMap::default();
    let mut sampler_buffer_binding_map = naga::back::hlsl::SamplerIndexBufferBindingMap::default();
    let mut cbv: u32 = 0;
    let mut srv: u32 = 0;
    let mut uav: u32 = 0;

    for (group, entries) in groups.iter().enumerate() {
        let group = group as u32;
        for entry in entries {
            let key = naga::ResourceBinding {
                group,
                binding: entry.binding,
            };
            let register = match entry.ty {
                BindingType::Buffer {
                    ty: BufferBindingType::Uniform,
                    ..
                } => {
                    let register = cbv;
                    cbv += 1;
                    register
                }
                BindingType::Buffer {
                    ty: BufferBindingType::Storage { read_only },
                    ..
                } => {
                    if read_only {
                        let register = srv;
                        srv += 1;
                        register
                    } else {
                        let register = uav;
                        uav += 1;
                        register
                    }
                }
                BindingType::Texture { .. } => {
                    let register = srv;
                    srv += 1;
                    register
                }
                BindingType::StorageTexture { access, .. } => match access {
                    StorageTextureAccess::ReadOnly => {
                        let register = srv;
                        srv += 1;
                        register
                    }
                    _ => {
                        let register = uav;
                        uav += 1;
                        register
                    }
                },
                BindingType::Sampler(_) | BindingType::ExternalTexture | BindingType::AccelerationStructure { .. } => {
                    continue;
                }
            };
            binding_map.insert(key, target(0, register));
        }

        let mut sampler_index = 0u32;
        for entry in entries {
            if matches!(entry.ty, BindingType::Sampler(_)) {
                binding_map.insert(
                    naga::ResourceBinding {
                        group,
                        binding: entry.binding,
                    },
                    target(255, sampler_index),
                );
                sampler_index += 1;
            }
        }
        if sampler_index != 0 {
            sampler_buffer_binding_map.insert(naga::back::hlsl::SamplerIndexBufferKey { group }, target(0, srv));
            srv += 1;
        }
    }

    Options {
        shader_model: ShaderModel::V6_0,
        binding_map,
        fake_missing_bindings: false,
        special_constants_binding: Some(target(0, cbv)),
        immediates_target: None,
        sampler_heap_target: SamplerHeapBindTargets {
            standard_samplers: target(0, 0),
            comparison_samplers: target(0, 2048),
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

fn compile_stage(
    variant: &StageVariant,
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    options: &Options,
    stem: &str,
    hlsl_dir: &Path,
    out_dir: &Path,
    manifest: &mut String,
) -> String {
    let constants = yu_shader::backend::constants(variant.constants);
    let (m, mi) = plan::specialize(module, info, variant.stage, variant.entry, &constants)
        .unwrap_or_else(|e| panic!("specialize {stem}:{}: {e}", variant.entry));
    let pipeline_options = PipelineOptions {
        entry_point: Some((variant.stage, variant.entry.to_string())),
        multisampled: false,
    };
    let fragment_name = if variant.stage == naga::ShaderStage::Vertex {
        m.entry_points
            .iter()
            .find(|e| e.stage == naga::ShaderStage::Fragment)
            .map(|e| e.name.clone())
    } else {
        None
    };
    let fragment = fragment_name
        .as_deref()
        .and_then(|name| naga::back::hlsl::FragmentEntryPoint::new(&m, name));
    let mut source = String::new();
    let mut writer = naga::back::hlsl::Writer::new(&mut source, options, &pipeline_options);
    let mut reflection = writer
        .write(&m, &mi, fragment.as_ref())
        .unwrap_or_else(|e| panic!("HLSL write {stem}: {e:?}"));
    let hlsl_entry = reflection
        .entry_point_names
        .pop()
        .expect("one entry point name")
        .expect("entry point name ok");

    let file_id = format!("{stem}.{}", variant.entry);
    let hlsl_path = hlsl_dir.join(format!("{file_id}.hlsl"));
    fs::write(&hlsl_path, &source).expect("write hlsl");
    let profile = match variant.stage {
        naga::ShaderStage::Vertex => "vs_6_0",
        naga::ShaderStage::Fragment => "ps_6_0",
        naga::ShaderStage::Compute => "cs_6_0",
        _ => panic!("unsupported stage for {stem}"),
    };
    let rel = hlsl_path
        .strip_prefix(out_dir)
        .unwrap()
        .to_string_lossy()
        .replace('\\', "/");
    manifest.push_str(&format!("{rel}\t{hlsl_entry}\t{profile}\t{file_id}\n"));
    let index = m
        .entry_points
        .iter()
        .position(|e| e.stage == variant.stage && e.name == variant.entry)
        .unwrap_or_else(|| panic!("entry {} not found after overrides", variant.entry));
    let wg = m.entry_points[index].workgroup_size;
    format!("{} {} {} {}", variant.entry, wg[0], wg[1], wg[2])
}

fn main() {
    let mut args = std::env::args_os().skip(1);
    let out_dir = PathBuf::from(args.next().expect("usage: dxil-pack <out-dir>"));
    fs::create_dir_all(&out_dir).expect("create out-dir");
    for entry in fs::read_dir(&out_dir).expect("list out-dir") {
        let path = entry.expect("dir entry").path();
        if path.extension().is_some_and(|ext| ext == "entries" || ext == "dxil") {
            let _ = fs::remove_file(path);
        }
    }

    let hlsl_dir = out_dir.join("hlsl");
    let _ = fs::remove_dir_all(&hlsl_dir);
    fs::create_dir_all(&hlsl_dir).expect("create hlsl dir");

    let mut manifest = String::new();
    let mut written = BTreeSet::new();
    let mut entries_by_stem: Vec<(String, Vec<String>)> = Vec::new();
    for spec in plan::programs() {
        let (module, info) = plan::parse(spec.program).unwrap_or_else(|e| panic!("{e}"));
        let options = hlsl_options(&(spec.groups)());
        for variant in plan::stages_of(spec.program) {
            let stem = plan::desktop_stem(variant);
            let row = compile_stage(
                variant,
                &module,
                &info,
                &options,
                &stem,
                &hlsl_dir,
                &out_dir,
                &mut manifest,
            );
            written.insert(format!("{stem}.{}", variant.entry));
            match entries_by_stem.iter_mut().find(|(existing, _)| *existing == stem) {
                Some((_, rows)) => rows.push(row),
                None => entries_by_stem.push((stem, vec![row])),
            }
        }
    }
    for (stem, rows) in entries_by_stem {
        let mut text = format!("# plan={}\n", plan::plan_hash());
        text.push_str(&rows.join("\n"));
        text.push('\n');
        fs::write(out_dir.join(format!("{stem}.entries")), text).expect("write entries");
    }

    fs::write(out_dir.join("build-list.txt"), &manifest).expect("write build list");
    println!(
        "dxil-pack: wrote {} HLSL entry points into {}",
        written.len(),
        hlsl_dir.display()
    );
}
