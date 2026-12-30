use std::collections::BTreeMap;

use naga::ShaderStage;
use naga::back::spv;
use naga::back::spv::PipelineOptions;
use naga::back::spv::WriterFlags;
use naga::valid::ModuleInfo;

pub struct Source {
    pub words: Vec<u32>,
    pub workgroup_size: [u32; 3],
}

fn binding_map(module: &naga::Module) -> spv::BindingMap {
    let mut keys: Vec<naga::ResourceBinding> = Vec::new();
    for (_, var) in module.global_variables.iter() {
        if let Some(binding) = var.binding
            && !keys
                .iter()
                .any(|seen| seen.group == binding.group && seen.binding == binding.binding)
        {
            keys.push(binding);
        }
    }
    keys.sort_by_key(|binding| (binding.group, binding.binding));

    let mut map = spv::BindingMap::default();
    let mut next_binding: BTreeMap<u32, u32> = BTreeMap::new();
    for binding in keys {
        let next = next_binding.entry(binding.group).or_insert(0);
        let array_size = module
            .global_variables
            .iter()
            .find(|(_, var)| {
                var.binding
                    .is_some_and(|own| own.group == binding.group && own.binding == binding.binding)
            })
            .and_then(|(_, var)| match module.types[var.ty].inner {
                naga::TypeInner::BindingArray {
                    size: naga::ArraySize::Constant(count),
                    ..
                } => Some(count.get()),
                _ => None,
            });
        map.insert(
            binding,
            spv::BindingInfo {
                descriptor_set: binding.group,
                binding: *next,
                binding_array_size: array_size,
                external_texture: false,
            },
        );
        *next += 1;
    }
    map
}

pub fn write(module: &naga::Module, info: &ModuleInfo, stage: ShaderStage, entry: &str) -> Result<Source, String> {
    let options = spv::Options {
        lang_version: (1, 3),
        flags: WriterFlags::LABEL_VARYINGS | WriterFlags::FORCE_POINT_SIZE,
        fake_missing_bindings: false,
        binding_map: binding_map(module),
        ..spv::Options::default()
    };
    let pipeline_options = PipelineOptions {
        shader_stage: stage,
        entry_point: entry.to_string(),
    };
    let words = spv::write_vec(module, info, &options, Some(&pipeline_options))
        .map_err(|error| format!("SPIR-V output for {entry} failed: {error:?}"))?;
    let point = module
        .entry_points
        .iter()
        .find(|point| point.stage == stage && point.name == entry)
        .ok_or_else(|| format!("{entry} is not declared with stage {stage:?}"))?;
    Ok(Source {
        words,
        workgroup_size: point.workgroup_size,
    })
}
