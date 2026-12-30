mod bindings;
mod shadows;

pub use bindings::group_slots;
pub use bindings::layout_binding_map;
use naga::Expression;
use naga::back::PipelineConstants;
use naga::back::glsl;
use naga::back::pipeline_constants::process_overrides;
use naga::valid::ModuleInfo;
use sha2::Digest;
use sha2::Sha256;

use crate::backend::glsl::bindings::split_shared_images;

pub const LAST_TEXTURE_UNIT: u8 = 31;

pub const FIRST_INSTANCE_SLOT: u32 = 15;
pub const PUSH_CONSTANT_SLOT: u32 = 14;

fn adapt(glsl: &mut String) -> (bool, bool) {
    shadows::drop_shadow_lod(glsl);
    shadows::unshadow_uncompared(glsl);
    shadows::fold_dead_shadows(glsl);
    const FIRST: &str = "naga_vs_first_instance";
    let loose = format!("uniform uint {FIRST};");
    let first = glsl.contains(&loose);
    if first {
        *glsl = glsl.replace(
            &loose,
            &format!("layout(std140, binding = {FIRST_INSTANCE_SLOT}) uniform {FIRST}_block {{ uint {FIRST}; }};"),
        );
    }
    let mut push_constants = false;
    let mut from = 0;
    while let Some(i) = glsl[from..].find("\nuniform ").map(|i| i + from) {
        let fin = i + glsl[i..].find(';').unwrap_or(0);
        let decl = &glsl[i + 9..fin];
        from = fin;
        let Some((kind, name)) = decl.split_once(' ') else {
            continue;
        };
        if !name.starts_with("_push_constant_binding_") {
            continue;
        }
        let mem_block =
            format!("\nlayout(std140, binding = {PUSH_CONSTANT_SLOT}) uniform {name}_block {{ {kind} {name}; }}");
        glsl.replace_range(i..fin, &mem_block);
        from = i + mem_block.len();
        push_constants = true;
    }
    (first, push_constants)
}

pub struct Options<'a> {
    pub entry_point: &'a str,
    pub constants: &'a PipelineConstants,
    pub slots: &'a [Box<[u8]>],
    pub base_binding_map: &'a glsl::BindingMap,
    pub zero_initialize_workgroup_memory: bool,
    pub last_unit: u8,
    pub sampling: &'a mut Sampling,
}

#[derive(Debug, Default, Clone, PartialEq, Eq)]
pub struct Sampling {
    pub textures: Vec<(u8, u8, Option<u8>)>,
    pub images: Vec<u8>,
}

pub struct Source {
    pub stage: naga::ShaderStage,
    pub text: String,
    pub key: String,
    pub first_instance: bool,
    pub push_constants: bool,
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

pub fn write(
    module: &naga::Module,
    info: &ModuleInfo,
    stage: naga::ShaderStage,
    params: Options<'_>,
) -> Result<Source, String> {
    let Options {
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
    let (output, reflection, _, _) = emit(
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
    Ok(Source {
        stage,
        text: output,
        key,
        first_instance,
        push_constants,
    })
}

fn emit(
    module: &naga::Module,
    info: &ModuleInfo,
    stage: naga::ShaderStage,
    entry: &str,
    binding_map: naga::back::glsl::BindingMap,
    zero_workgroup_memory: bool,
) -> Result<(String, naga::back::glsl::ReflectionInfo, bool, bool), String> {
    use naga::back::glsl;

    let options = glsl::Options {
        version: glsl::Version::Desktop(450),
        writer_flags: glsl::WriterFlags::FORCE_POINT_SIZE,
        binding_map,
        zero_initialize_workgroup_memory: zero_workgroup_memory,
    };
    let pipeline = glsl::PipelineOptions {
        shader_stage: stage,
        entry_point: entry.into(),
        multiview: None,
    };
    let policies = naga::proc::BoundsCheckPolicies {
        image_load: naga::proc::BoundsCheckPolicy::ReadZeroSkipWrite,
        ..Default::default()
    };
    let mut output = String::new();
    let reflection = glsl::Writer::new(&mut output, module, info, &options, &pipeline, policies)
        .and_then(|mut w| w.write())
        .map_err(|e| e.to_string())?;
    let (first, push_constants) = adapt(&mut output);
    Ok((output, reflection, first, push_constants))
}
