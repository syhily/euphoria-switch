mod constants;

pub use constants::hide_unused;
use naga::ShaderStage;
use naga::back::msl;
use naga::back::msl::PipelineOptions;
use naga::back::msl::VertexBufferMapping;
use naga::back::msl::VertexBufferStepMode;
use naga::valid::ModuleInfo;
use wgpu_types::BindGroupLayoutEntry;
use wgpu_types::BindingType;
use wgpu_types::ShaderStages;
use wgpu_types::VertexFormat;

pub struct Source {
    pub text: String,
    pub entry_name: String,
    pub workgroup_size: [u32; 3],
}

pub fn entry_point_resources(
    groups: &[Vec<BindGroupLayoutEntry>],
    stage: ShaderStage,
) -> Result<msl::EntryPointResources, String> {
    let visibility = match stage {
        ShaderStage::Vertex => ShaderStages::VERTEX,
        ShaderStage::Fragment => ShaderStages::FRAGMENT,
        ShaderStage::Compute => ShaderStages::COMPUTE,
        _ => return Err(format!("MSL resources for {stage:?} are not supported")),
    };
    let mut buffers: u8 = 0;
    let mut textures: u8 = 0;
    let mut samplers: u8 = 0;
    let mut need_sizes = false;
    let mut resources = msl::BindingMap::default();
    for (group, entries) in groups.iter().enumerate() {
        for entry in entries {
            if !entry.visibility.contains(visibility) {
                continue;
            }
            let mut target = msl::BindTarget::default();
            match entry.ty {
                BindingType::Buffer { ty, .. } => {
                    target.buffer = Some(buffers);
                    buffers += 1;
                    if let wgpu_types::BufferBindingType::Storage { read_only } = ty {
                        target.mutable = !read_only;
                        need_sizes = true;
                    }
                }
                BindingType::Sampler(_) => {
                    target.sampler = Some(msl::BindSamplerTarget::Resource(samplers));
                    samplers += 1;
                }
                BindingType::Texture { .. } => {
                    target.texture = Some(textures);
                    textures += 1;
                }
                BindingType::StorageTexture { access, .. } => {
                    target.texture = Some(textures);
                    textures += 1;
                    target.mutable = !matches!(access, wgpu_types::StorageTextureAccess::ReadOnly);
                }
                other => return Err(format!("MSL resources do not support {other:?}")),
            }
            resources.insert(
                naga::ResourceBinding {
                    group: group as u32,
                    binding: entry.binding,
                },
                target,
            );
        }
    }
    let sizes_buffer = if need_sizes || stage == ShaderStage::Vertex {
        Some(buffers)
    } else {
        None
    };
    Ok(msl::EntryPointResources {
        sizes_buffer,
        resources,
        immediates_buffer: None,
    })
}

fn vertex_mappings() -> Vec<VertexBufferMapping> {
    vec![VertexBufferMapping {
        id: 30,
        stride: 20,
        step_mode: VertexBufferStepMode::ByVertex,
        attributes: vec![
            msl::AttributeMapping {
                shader_location: 0,
                offset: 0,
                format: VertexFormat::Float32x2,
            },
            msl::AttributeMapping {
                shader_location: 1,
                offset: 8,
                format: VertexFormat::Float32x2,
            },
            msl::AttributeMapping {
                shader_location: 2,
                offset: 16,
                format: VertexFormat::Float32,
            },
        ],
    }]
}

pub fn write(
    module: &naga::Module,
    info: &ModuleInfo,
    stage: ShaderStage,
    entry: &str,
    groups: &[Vec<BindGroupLayoutEntry>],
    vertex_buffers: bool,
) -> Result<Source, String> {
    let ep_index = module
        .entry_points
        .iter()
        .position(|point| point.stage == stage && point.name == entry)
        .ok_or_else(|| format!("{entry} is not declared with stage {stage:?}"))?;
    let mut module = module.clone();
    constants::hide_unused(&mut module, info, ep_index);
    let mut per_entry_map = msl::EntryPointResourceMap::new();
    per_entry_map.insert(entry.to_string(), entry_point_resources(groups, stage)?);
    let options = msl::Options {
        lang_version: (2, 4),
        fake_missing_bindings: false,
        per_entry_point_map: per_entry_map,
        ..Default::default()
    };
    let pipeline_options = PipelineOptions {
        entry_point: Some((stage, entry.to_string())),
        allow_and_force_point_size: false,
        vertex_pulling_transform: false,
        vertex_buffer_mappings: if stage == ShaderStage::Vertex && vertex_buffers {
            vertex_mappings()
        } else {
            Vec::new()
        },
        binding_array_length_map: Default::default(),
    };
    let (text, translated) = msl::write_string(&module, info, &options, &pipeline_options)
        .map_err(|error| format!("MSL output for {entry} failed: {error:?}"))?;
    let entry_name = translated.entry_point_names[0]
        .as_ref()
        .map_err(|error| format!("MSL entry {entry} was skipped: {error:?}"))?
        .clone();
    Ok(Source {
        text,
        entry_name,
        workgroup_size: module.entry_points[ep_index].workgroup_size,
    })
}
