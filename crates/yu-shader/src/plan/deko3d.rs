use crate::backend;
use crate::backend::Layout;
use crate::backend::glsl;
use crate::backend::glsl::Options;
use crate::backend::glsl::Sampling;
use crate::backend::glsl::Source;
use crate::plan::program_spec;
use crate::plan::stages;

pub struct Deko3dStage {
    pub output: Source,
    pub variant: &'static crate::plan::StageVariant,
}

pub fn deko3d_pack() -> Result<Vec<Deko3dStage>, String> {
    let mut pack = Vec::with_capacity(stages().len());
    let mut sampling = Sampling::default();
    for variant in stages() {
        if variant.stage != naga::ShaderStage::Fragment {
            sampling = Sampling::default();
        }
        let output = deko3d_glsl(variant, &mut sampling)?;
        pack.push(Deko3dStage { output, variant });
    }
    Ok(pack)
}

pub fn deko3d_glsl(variant: &crate::plan::StageVariant, sampling: &mut Sampling) -> Result<Source, String> {
    let Layout { groups, .. } = program_spec(variant.program).layout();
    let (module, info) = crate::plan::parse(variant.program)?;
    let slots: Vec<Box<[u8]>> = groups.iter().map(|group| glsl::group_slots(Some(group))).collect();
    let binding_map = glsl::layout_binding_map(
        groups
            .iter()
            .enumerate()
            .map(|(index, group)| (index as u32, group.as_slice())),
    );
    let constants = backend::constants(variant.constants);
    glsl::write(
        &module,
        &info,
        variant.stage,
        Options {
            entry_point: variant.entry,
            constants: &constants,
            slots: &slots,
            base_binding_map: &binding_map,
            zero_initialize_workgroup_memory: true,
            last_unit: glsl::LAST_TEXTURE_UNIT,
            sampling,
        },
    )
}
