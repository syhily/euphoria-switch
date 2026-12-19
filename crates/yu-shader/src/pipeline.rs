use naga::Expression;
use naga::Handle;
use naga::back::PipelineConstants;
use naga::back::glsl;
use naga::back::pipeline_constants::process_overrides;
use sha2::Digest;
use sha2::Sha256;
use wgpu_types as wgt;

use crate::write_glsl;

pub struct StageBuildOptions<'a> {
    pub entry_point: &'a str,
    pub constants: &'a PipelineConstants,
    pub slots: &'a [Box<[u8]>],
    pub base_binding_map: &'a glsl::BindingMap,
    pub zero_initialize_workgroup_memory: bool,
    pub last_unit: u8,
    pub sampling: &'a mut StageSampling,
}

const SPLIT_GROUP: u32 = 0xffff;

type ReusedUnit = (
    usize,
    Handle<Expression>,
    Handle<naga::GlobalVariable>,
    Handle<naga::GlobalVariable>,
);

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct StageSampling {
    pub textures: Vec<(u8, u8, Option<u8>)>,
    pub images: Vec<u8>,
}

pub struct StageOutput {
    pub stage: naga::ShaderStage,
    pub glsl: String,
    pub key: String,
    pub first_instance: bool,
    pub push_constants: bool,
}

pub fn group_slots(group: Option<&[wgt::BindGroupLayoutEntry]>) -> Box<[u8]> {
    let mut ordered: Vec<&wgt::BindGroupLayoutEntry> = group.unwrap_or(&[]).iter().collect();
    ordered.sort_by_key(|e| e.binding);
    let mut counts = [0u8; 5];
    let max_binding = ordered.iter().map(|e| e.binding as usize + 1).max().unwrap_or(0);
    let mut slots = vec![!0u8; max_binding].into_boxed_slice();
    for e in ordered {
        if let Some(kind) = binding_kind(e.ty) {
            slots[e.binding as usize] = counts[kind as usize];
            counts[kind as usize] += e.count.map_or(1, |c| c.get() as u8);
        }
    }
    slots
}

pub fn layout_binding_map<'a>(
    groups: impl IntoIterator<Item = (u32, &'a [wgt::BindGroupLayoutEntry])>,
) -> glsl::BindingMap {
    let mut counts = [0u8; 5];
    let mut map = glsl::BindingMap::default();
    let mut entries: Vec<(u32, u32, wgt::BindingType, u32)> = Vec::new();
    for (g, group) in groups {
        for e in group {
            if binding_kind(e.ty).is_some() {
                let count = e.count.map_or(1, |c| c.get());
                entries.push((g, e.binding, e.ty, count));
            }
        }
    }
    entries.sort_by_key(|(g, b, _, _)| (*g, *b));
    for (g, b, ty, count) in entries {
        if let Some(kind) = binding_kind(ty) {
            map.insert(naga::ResourceBinding { group: g, binding: b }, counts[kind as usize]);
            counts[kind as usize] += count.min(u32::from(u8::MAX)) as u8;
        }
    }
    map
}

fn binding_kind(ty: wgt::BindingType) -> Option<u8> {
    match ty {
        wgt::BindingType::Buffer {
            ty: wgt::BufferBindingType::Uniform,
            ..
        } => Some(0),
        wgt::BindingType::Buffer { .. } => Some(1),
        wgt::BindingType::Texture { .. } => Some(2),
        wgt::BindingType::Sampler(_) => Some(3),
        wgt::BindingType::StorageTexture { .. } => Some(4),
        _ => None,
    }
}

pub fn needs_override_processing(module: &naga::Module, constants: &PipelineConstants) -> bool {
    if !constants.is_empty() || module.entry_points.len() > 1 {
        return true;
    }
    if module.overrides.is_empty() {
        return false;
    }
    let has_override =
        |exprs: &naga::Arena<Expression>| exprs.iter().any(|(_, expr)| matches!(expr, Expression::Override(_)));
    has_override(&module.global_expressions)
        || module.functions.iter().any(|(_, f)| has_override(&f.expressions))
        || module
            .entry_points
            .iter()
            .any(|ep| has_override(&ep.function.expressions) || ep.workgroup_size_overrides.is_some())
}

pub fn split_shared_images(
    module: &mut naga::Module,
    binding_map: &mut glsl::BindingMap,
    spare_units: &mut impl Iterator<Item = u8>,
) -> Vec<(naga::ResourceBinding, naga::ResourceBinding)> {
    let mut uses: Vec<ReusedUnit> = Vec::new();
    let functions = module.functions.len();
    for (index, f) in module
        .functions
        .iter()
        .map(|(_, f)| f)
        .chain(module.entry_points.iter().map(|ep| &ep.function))
        .enumerate()
    {
        for (_, expression) in f.expressions.iter() {
            let Expression::ImageSample { image, sampler, .. } = *expression else {
                continue;
            };
            if let (Expression::GlobalVariable(t), Expression::GlobalVariable(s)) =
                (&f.expressions[image], &f.expressions[sampler])
            {
                uses.push((index, image, *t, *s));
            }
        }
    }
    let mut made = Vec::new();
    let mut textures: Vec<Handle<naga::GlobalVariable>> = uses.iter().map(|u| u.2).collect();
    textures.sort();
    textures.dedup();
    for texture in textures {
        let mut samplers: Vec<Handle<naga::GlobalVariable>> = Vec::new();
        for u in uses.iter().filter(|u| u.2 == texture) {
            if !samplers.contains(&u.3) {
                samplers.push(u.3);
            }
        }
        let Some(own) = module.global_variables[texture].binding else {
            continue;
        };
        for &sampler in samplers.iter().skip(1) {
            let mine: Vec<_> = uses.iter().filter(|u| u.2 == texture && u.3 == sampler).collect();

            if mine
                .iter()
                .any(|m| uses.iter().any(|u| u.0 == m.0 && u.1 == m.1 && u.3 != sampler))
            {
                continue;
            }
            let Some(unit) = spare_units.next() else {
                break;
            };
            let binding = naga::ResourceBinding {
                group: SPLIT_GROUP,
                binding: made.len() as u32,
            };
            let mut copy = module.global_variables[texture].clone();
            copy.name = copy.name.map(|n| format!("{n}_split{}", made.len()));
            copy.binding = Some(binding);
            let copy = module.global_variables.append(copy, naga::Span::UNDEFINED);
            binding_map.insert(binding, unit);
            for m in mine {
                let f = if m.0 < functions {
                    module.functions.iter_mut().nth(m.0).map(|(_, f)| f)
                } else {
                    module.entry_points.get_mut(m.0 - functions).map(|ep| &mut ep.function)
                };
                if let Some(f) = f {
                    f.expressions[m.1] = Expression::GlobalVariable(copy);
                }
            }
            made.push((binding, own));
        }
    }
    made
}

pub fn build_stage(
    module: &naga::Module,
    info: &naga::valid::ModuleInfo,
    stage: naga::ShaderStage,
    params: StageBuildOptions<'_>,
) -> Result<StageOutput, String> {
    let StageBuildOptions {
        entry_point,
        constants,
        slots,
        base_binding_map,
        zero_initialize_workgroup_memory,
        last_unit,
        sampling,
    } = params;
    let slot_of = |br: &naga::ResourceBinding| -> Result<u8, String> {
        slots
            .get(br.group as usize)
            .and_then(|group| group.get(br.binding as usize))
            .copied()
            .filter(|s| *s != !0u8)
            .ok_or_else(|| format!("resource binding {br:?} missing from pipeline layout"))
    };

    let (module, info) = if needs_override_processing(module, constants) {
        let (m, i) = process_overrides(module, info, Some((stage, entry_point)), constants)
            .map_err(|e| format!("override processing failed: {e}"))?;
        (m.into_owned(), i.into_owned())
    } else {
        (module.clone(), info.clone())
    };

    let mut binding_map = base_binding_map.clone();
    let taken = sampling
        .textures
        .iter()
        .filter(|(unit, texture, _)| unit != texture)
        .count() as u8;
    let mut spare_units = (0..=last_unit.saturating_sub(taken)).rev();
    let mut module = module;
    let splits = split_shared_images(&mut module, &mut binding_map, &mut spare_units);
    let info = if splits.is_empty() {
        info
    } else {
        naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
            .validate(&module)
            .map_err(|e| format!("split image module validation failed: {e:?}"))?
    };
    let (output, reflection, _, _) = write_glsl(
        &module,
        &info,
        stage,
        entry_point,
        binding_map.clone(),
        zero_initialize_workgroup_memory,
    )?;

    for (_, m) in reflection.texture_mapping {
        let var = &module.global_variables[m.texture];
        let binding = var.binding.as_ref().expect("reflected texture has binding");
        let (unit, slot) = match splits.iter().find(|(made, _)| made == binding) {
            Some((made, own)) => (binding_map[made], slot_of(own)?),
            None => {
                let s = slot_of(binding)?;
                (s, s)
            }
        };
        let storage = matches!(
            module.types[var.ty].inner,
            naga::TypeInner::Image {
                class: naga::ImageClass::Storage { .. },
                ..
            }
        );
        if storage {
            if !sampling.images.contains(&slot) {
                sampling.images.push(slot);
            }
            continue;
        }
        let sampler = m
            .sampler
            .map(|s| {
                module.global_variables[s]
                    .binding
                    .as_ref()
                    .ok_or_else(|| "reflected sampler has no binding".to_string())
                    .and_then(slot_of)
            })
            .transpose()?;
        if !sampling.textures.iter().any(|(u, _, _)| *u == unit) {
            sampling.textures.push((unit, slot, sampler));
        }
    }

    let key = format!("{:x}", Sha256::digest(output.as_bytes()));
    let push_constants = output.contains("_push_constant_binding_");
    let first_instance = output.contains(glsl::FIRST_INSTANCE_BINDING);
    Ok(StageOutput {
        stage,
        glsl: output,
        key,
        first_instance,
        push_constants,
    })
}

pub fn constants_map(pairs: &[(&str, f64)]) -> PipelineConstants {
    pairs.iter().map(|(k, v)| ((*k).to_string(), *v)).collect()
}
