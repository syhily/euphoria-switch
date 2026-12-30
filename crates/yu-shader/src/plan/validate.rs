use std::collections::BTreeSet;

use naga::AddressSpace;
use naga::ImageClass;
use naga::StorageAccess;
use naga::TypeInner;
use naga::back::PipelineConstants;
use naga::valid::ModuleInfo;
use wgpu_types::BindGroupLayoutEntry;
use wgpu_types::BindingType;
use wgpu_types::BufferBindingType;
use wgpu_types::SamplerBindingType;
use wgpu_types::StorageTextureAccess;

use crate::backend;
use crate::plan::StageVariant;
use crate::plan::parse;
use crate::plan::program_spec;
use crate::plan::specialize;
use crate::plan::stage_name;

fn storage_texture_access(access: StorageAccess) -> StorageTextureAccess {
    match (
        access.contains(StorageAccess::LOAD),
        access.contains(StorageAccess::STORE),
    ) {
        (true, false) => StorageTextureAccess::ReadOnly,
        (false, true) => StorageTextureAccess::WriteOnly,
        _ => StorageTextureAccess::ReadWrite,
    }
}

fn binding_compatible(var: &naga::GlobalVariable, module: &naga::Module, entry: &BindGroupLayoutEntry) -> bool {
    let mut inner = &module.types[var.ty].inner;
    if let TypeInner::BindingArray { base, .. } = inner {
        inner = &module.types[*base].inner;
    }
    match (inner, &entry.ty) {
        (
            TypeInner::Image {
                class: ImageClass::Sampled { multi, .. } | ImageClass::Depth { multi },
                ..
            },
            BindingType::Texture { multisampled, .. },
        ) => *multi == *multisampled,
        (
            TypeInner::Image {
                class: ImageClass::Storage { access, .. },
                ..
            },
            BindingType::StorageTexture { access: expected, .. },
        ) => storage_texture_access(*access) == *expected,
        (TypeInner::Sampler { comparison }, BindingType::Sampler(kind)) => matches!(
            (*comparison, kind),
            (false, SamplerBindingType::Filtering | SamplerBindingType::NonFiltering)
                | (true, SamplerBindingType::Comparison)
        ),
        (
            _,
            BindingType::Buffer {
                ty: BufferBindingType::Uniform,
                ..
            },
        ) => var.space == AddressSpace::Uniform,
        (
            _,
            BindingType::Buffer {
                ty: BufferBindingType::Storage { read_only },
                ..
            },
        ) => match var.space {
            AddressSpace::Storage { access } => access.contains(StorageAccess::STORE) != *read_only,
            _ => false,
        },
        _ => false,
    }
}

pub fn check_structure(variant: &StageVariant, module: &naga::Module, info: &ModuleInfo, errors: &mut Vec<String>) {
    let spec = program_spec(variant.program);
    let label = || format!("{} / {}", spec.name, variant.entry);
    let entry_index = module
        .entry_points
        .iter()
        .position(|point| point.name == variant.entry && point.stage == variant.stage);
    if entry_index.is_none() {
        errors.push(format!(
            "{}: entry {:?} is not declared with stage {:?}",
            label(),
            variant.entry,
            variant.stage
        ));
    }
    let overrides: BTreeSet<&str> = module
        .overrides
        .iter()
        .filter_map(|(_, item)| item.name.as_deref())
        .collect();
    for (name, value) in variant.constants {
        if !overrides.contains(name) {
            errors.push(format!("{}: constant {name} is not a declared override", label()));
        }
        if !value.is_finite() {
            errors.push(format!("{}: constant {name} is not finite", label()));
        }
    }
    let groups = (spec.groups)();
    let visibility = stage_name(variant.stage);
    for (handle, var) in module.global_variables.iter() {
        let Some(binding) = var.binding else { continue };
        if let Some(index) = entry_index
            && info.get_entry_point(index)[handle].is_empty()
        {
            continue;
        }
        let Some(group) = groups.get(binding.group as usize) else {
            errors.push(format!(
                "{}: @group({}) is outside the {} group(s) of the layout",
                label(),
                binding.group,
                groups.len()
            ));
            continue;
        };
        let Some(entry) = group.iter().find(|entry| entry.binding == binding.binding) else {
            errors.push(format!(
                "{}: @binding({}) is not declared in @group({}) of the layout",
                label(),
                binding.binding,
                binding.group
            ));
            continue;
        };
        if !binding_compatible(var, module, entry) {
            errors.push(format!(
                "{}: @group({}) @binding({}) type does not match the layout ({:?})",
                label(),
                binding.group,
                binding.binding,
                entry.ty
            ));
        }
        if !entry.visibility.contains(visibility) {
            errors.push(format!(
                "{}: @group({}) @binding({}) is not visible to {:?}",
                label(),
                binding.group,
                binding.binding,
                variant.stage
            ));
        }
    }
}

pub fn validate(variant: &StageVariant, targets: &[backend::Target]) -> Result<(), Vec<String>> {
    let mut errors = Vec::new();
    for target in targets {
        if !target.enabled() {
            errors.push(format!("{target:?} code generation is not compiled in"));
        }
    }
    let (module, info) = match parse(variant.program) {
        Ok(parsed) => parsed,
        Err(error) => {
            errors.push(error);
            return Err(errors);
        }
    };
    check_structure(variant, &module, &info, &mut errors);
    let constants: PipelineConstants = variant
        .constants
        .iter()
        .map(|(name, value)| ((*name).to_string(), *value))
        .collect();
    let (specialized, specialized_info) = match specialize(&module, &info, variant.stage, variant.entry, &constants) {
        Ok(specialized) => specialized,
        Err(error) => {
            errors.push(error);
            return Err(errors);
        }
    };
    let spec = program_spec(variant.program);
    let groups = (spec.groups)();
    for target in targets.iter().filter(|target| target.enabled()) {
        if let Err(error) = backend::check_codegen(
            *target,
            &specialized,
            &specialized_info,
            variant.stage,
            variant.entry,
            &groups,
            spec.vertex_buffers,
        ) {
            errors.push(error);
        }
    }
    if errors.is_empty() { Ok(()) } else { Err(errors) }
}
