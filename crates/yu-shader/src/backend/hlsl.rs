use std::collections::BTreeMap;

use naga::ShaderStage;
use naga::back::hlsl;
use naga::back::hlsl::BindTarget;
use naga::back::hlsl::Options;
use naga::back::hlsl::PipelineOptions;
use naga::back::hlsl::SamplerHeapBindTargets;
use naga::back::hlsl::ShaderModel;
use naga::valid::ModuleInfo;
use wgpu_types::BindGroupLayoutEntry;
use wgpu_types::BindingType;
use wgpu_types::BufferBindingType;
use wgpu_types::StorageTextureAccess;

pub struct Source {
    pub text: String,
    pub entry_name: String,
    pub workgroup_size: [u32; 3],
}

fn target(space: u8, register: u32) -> BindTarget {
    BindTarget {
        space,
        register,
        binding_array_size: None,
        dynamic_storage_buffer_offsets_index: None,
        restrict_indexing: false,
    }
}

fn options(groups: &[Vec<BindGroupLayoutEntry>]) -> Options {
    let mut binding_map = BTreeMap::default();
    let mut sampler_buffer_binding_map = hlsl::SamplerIndexBufferBindingMap::default();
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
            sampler_buffer_binding_map.insert(hlsl::SamplerIndexBufferKey { group }, target(0, srv));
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

pub fn write(
    module: &naga::Module,
    info: &ModuleInfo,
    stage: ShaderStage,
    entry: &str,
    groups: &[Vec<BindGroupLayoutEntry>],
) -> Result<Source, String> {
    let pipeline_options = PipelineOptions {
        entry_point: Some((stage, entry.to_string())),
        multisampled: false,
    };
    let fragment_name = if stage == ShaderStage::Vertex {
        module
            .entry_points
            .iter()
            .find(|point| point.stage == ShaderStage::Fragment)
            .map(|point| point.name.clone())
    } else {
        None
    };
    let fragment = fragment_name
        .as_deref()
        .and_then(|name| hlsl::FragmentEntryPoint::new(module, name));
    let mut text = String::new();
    let options = options(groups);
    let mut writer = hlsl::Writer::new(&mut text, &options, &pipeline_options);
    let mut reflection = writer
        .write(module, info, fragment.as_ref())
        .map_err(|error| format!("HLSL output for {entry} failed: {error:?}"))?;
    let entry_name = reflection
        .entry_point_names
        .pop()
        .ok_or_else(|| format!("HLSL output for {entry} named no entry point"))?
        .map_err(|error| format!("HLSL entry {entry} was skipped: {error:?}"))?;
    let point = module
        .entry_points
        .iter()
        .find(|point| point.stage == stage && point.name == entry)
        .ok_or_else(|| format!("{entry} is not declared with stage {stage:?}"))?;
    Ok(Source {
        text,
        entry_name,
        workgroup_size: point.workgroup_size,
    })
}
