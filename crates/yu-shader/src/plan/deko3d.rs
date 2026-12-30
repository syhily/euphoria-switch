use naga::ShaderStage;
use naga::back::PipelineConstants;

use crate::pipeline::StageBuildOptions;
use crate::pipeline::StageOutput;
use crate::pipeline::StageSampling;
use crate::pipeline::group_slots;
use crate::pipeline::layout_binding_map;
use crate::plan::program_spec;
use crate::plan::stages;

pub const DEKO3D_LAST_TEXTURE_UNIT: u8 = 31;

pub struct Deko3dStage {
    pub output: StageOutput,
    pub variant: &'static crate::plan::StageVariant,
}

pub fn deko3d_pack() -> Result<Vec<Deko3dStage>, String> {
    let mut pack = Vec::with_capacity(stages().len());
    let mut sampling = StageSampling::default();
    for variant in stages() {
        if variant.stage != ShaderStage::Fragment {
            sampling = StageSampling::default();
        }
        let output = deko3d_glsl(variant, &mut sampling)?;
        pack.push(Deko3dStage { output, variant });
    }
    Ok(pack)
}

pub fn deko3d_glsl(variant: &crate::plan::StageVariant, sampling: &mut StageSampling) -> Result<StageOutput, String> {
    let spec = program_spec(variant.program);
    let (module, info) = crate::plan::parse(variant.program)?;
    let groups = (spec.groups)();
    let slots: Vec<Box<[u8]>> = groups.iter().map(|group| group_slots(Some(group))).collect();
    let binding_map = layout_binding_map(
        groups
            .iter()
            .enumerate()
            .map(|(index, group)| (index as u32, group.as_slice())),
    );
    let constants: PipelineConstants = variant
        .constants
        .iter()
        .map(|(name, value)| ((*name).to_string(), *value))
        .collect();
    crate::pipeline::build_stage(
        &module,
        &info,
        variant.stage,
        StageBuildOptions {
            entry_point: variant.entry,
            constants: &constants,
            slots: &slots,
            base_binding_map: &binding_map,
            zero_initialize_workgroup_memory: true,
            last_unit: DEKO3D_LAST_TEXTURE_UNIT,
            sampling,
        },
    )
}
