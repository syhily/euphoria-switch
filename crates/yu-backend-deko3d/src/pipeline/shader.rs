use std::string::String;
use std::vec::Vec;

use naga::back::glsl;
use wgpu_hal as hal;
use wgpu_types as wgt;

use crate::Device;
use crate::PipelineLayout;
use crate::ShaderModule;
use crate::pipeline::CompiledStage;
use crate::pipeline::LAST_UNIT;
use crate::pipeline::SPLIT_GROUP;
use crate::pipeline::Sampling;

type ReusedUnit = (
    usize,
    naga::Handle<naga::Expression>,
    naga::Handle<naga::GlobalVariable>,
    naga::Handle<naga::GlobalVariable>,
);

pub(super) fn split_shared_images(
    module: &mut naga::Module,
    binding_map: &mut glsl::BindingMap,
    spare_units: &mut impl Iterator<Item = u8>,
) -> Vec<(naga::ResourceBinding, naga::ResourceBinding)> {
    use naga::Expression;
    use naga::Handle;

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

impl Device {
    pub(super) fn glsl(
        &self,
        stage: &hal::ProgrammableStage<ShaderModule>,
        naga_stage: naga::ShaderStage,
        layout: &PipelineLayout,
        sampling: &mut Sampling,
    ) -> Result<String, hal::PipelineError> {
        let wgt_stage_flags = wgt_stage(naga_stage);
        let (module, info) = if needs_override_processing(&stage.module.naga.module, stage.constants) {
            naga::back::pipeline_constants::process_overrides(
                &stage.module.naga.module,
                &stage.module.naga.info,
                Some((naga_stage, stage.entry_point)),
                stage.constants,
            )
            .map_err(|e| hal::PipelineError::PipelineConstants(wgt_stage_flags, format!("{e}")))?
        } else {
            (
                std::borrow::Cow::Borrowed(stage.module.naga.module.as_ref()),
                std::borrow::Cow::Borrowed(&stage.module.naga.info),
            )
        };
        let mut binding_map = layout.binding_map.clone();

        let taken = sampling
            .textures
            .iter()
            .filter(|(unit, texture, _)| unit != texture)
            .count() as u8;
        let mut spare_units = (0..=LAST_UNIT - taken).rev();
        let mut module = module.into_owned();
        let splits = split_shared_images(&mut module, &mut binding_map, &mut spare_units);
        let info = if splits.is_empty() {
            info.into_owned()
        } else {
            naga::valid::Validator::new(naga::valid::ValidationFlags::all(), naga::valid::Capabilities::all())
                .validate(&module)
                .map_err(|e| hal::PipelineError::Linkage(wgt_stage_flags, format!("{e:?}")))?
        };
        let (output, reflection, _, _) = yu_shader::write_glsl(
            &module,
            &info,
            naga_stage,
            stage.entry_point,
            binding_map.clone(),
            stage.zero_initialize_workgroup_memory,
        )
        .map_err(|e| hal::PipelineError::Linkage(wgt_stage_flags, e))?;
        for (_, m) in reflection.texture_mapping {
            let var = &module.global_variables[m.texture];
            let binding = var.binding.as_ref().unwrap();

            let (unit, slot) = match splits.iter().find(|(made, _)| made == binding) {
                Some((made, own)) => (binding_map[made], layout.slot(own)),
                None => (layout.slot(binding), layout.slot(binding)),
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
                .map(|s| layout.slot(module.global_variables[s].binding.as_ref().unwrap()));
            if !sampling.textures.iter().any(|(u, _, _)| *u == unit) {
                sampling.textures.push((unit, slot, sampler));
            }
        }
        Ok(output)
    }

    pub(super) fn compile(
        &self,
        glsl: &str,
        naga_stage: naga::ShaderStage,
    ) -> Result<CompiledStage, hal::PipelineError> {
        use sha2::Digest;
        use sha2::Sha256;
        let key = format!("{:x}", Sha256::digest(glsl.as_bytes()));
        let dksh = load_precompiled(&key).ok_or_else(|| {
            let message = format!("precompiled DKSH {key} missing (romfs:/shaders/manifest.tsv)");
            log::error!("{message}");
            hal::PipelineError::Linkage(wgt_stage(naga_stage), message)
        })?;
        let shader = self
            .shared
            .code
            .lock()
            .load(&dksh)
            .ok_or_else(|| hal::PipelineError::Linkage(wgt_stage(naga_stage), "code memory full".into()))?;

        let word = |at: usize| {
            dksh.get(at..at + 4)
                .map_or(0, |b| u32::from_le_bytes([b[0], b[1], b[2], b[3]]))
        };
        let programs = word(16) as usize;
        Ok(CompiledStage {
            shader,
            cost: (word(programs + 8), word(programs + 20), word(12)),
        })
    }
}

pub(super) fn needs_override_processing(module: &naga::Module, constants: &naga::back::PipelineConstants) -> bool {
    if !constants.is_empty() || module.entry_points.len() > 1 {
        return true;
    }
    if module.overrides.is_empty() {
        return false;
    }
    let has_override = |exprs: &naga::Arena<naga::Expression>| {
        exprs
            .iter()
            .any(|(_, expr)| matches!(expr, naga::Expression::Override(_)))
    };
    has_override(&module.global_expressions)
        || module.functions.iter().any(|(_, f)| has_override(&f.expressions))
        || module
            .entry_points
            .iter()
            .any(|ep| has_override(&ep.function.expressions) || ep.workgroup_size_overrides.is_some())
}

pub(super) fn wgt_stage(e: naga::ShaderStage) -> wgt::ShaderStages {
    match e {
        naga::ShaderStage::Vertex => wgt::ShaderStages::VERTEX,
        naga::ShaderStage::Fragment => wgt::ShaderStages::FRAGMENT,
        _ => wgt::ShaderStages::COMPUTE,
    }
}

pub(super) fn load_precompiled(key: &str) -> Option<Vec<u8>> {
    use std::sync::OnceLock;
    static INDEX: OnceLock<std::collections::HashMap<String, String>> = OnceLock::new();
    let index = INDEX.get_or_init(|| {
        let mut map = std::collections::HashMap::new();
        let Ok(text) = std::fs::read_to_string("romfs:/shaders/manifest.tsv") else {
            return map;
        };
        for line in text.lines() {
            let mut parts = line.split('\t');
            if let (Some(k), Some(name)) = (parts.next(), parts.next()) {
                map.insert(k.to_string(), name.to_string());
            }
        }
        map
    });
    let name = index.get(key)?;
    std::fs::read(format!("romfs:/shaders/{name}")).ok()
}
