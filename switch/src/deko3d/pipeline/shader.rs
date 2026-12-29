use wgpu_hal as hal;
use wgpu_types as wgt;
use yu_shader::pipeline::StageBuildOptions;
use yu_shader::pipeline::StageOutput;

use crate::deko3d::Device;
use crate::deko3d::PipelineLayout;
use crate::deko3d::ShaderModule;
use crate::deko3d::pipeline::CompiledStage;
use crate::deko3d::pipeline::LAST_UNIT;
use crate::deko3d::pipeline::Sampling;

impl Device {
    pub(super) fn glsl(
        &self,
        stage: &hal::ProgrammableStage<ShaderModule>,
        naga_stage: naga::ShaderStage,
        layout: &PipelineLayout,
        sampling: &mut Sampling,
    ) -> Result<StageOutput, hal::PipelineError> {
        let slots: Vec<Box<[u8]>> = layout.groups.iter().map(|g| g.slots.clone()).collect();
        yu_shader::pipeline::build_stage(
            &stage.module.naga.module,
            &stage.module.naga.info,
            naga_stage,
            StageBuildOptions {
                entry_point: stage.entry_point,
                constants: stage.constants,
                slots: &slots,
                base_binding_map: &layout.binding_map,
                zero_initialize_workgroup_memory: stage.zero_initialize_workgroup_memory,
                last_unit: LAST_UNIT,
                sampling,
            },
        )
        .map_err(|e| hal::PipelineError::Linkage(wgt_stage(naga_stage), e))
    }

    pub(super) fn compile(
        &self,
        stage: &StageOutput,
        naga_stage: naga::ShaderStage,
    ) -> Result<CompiledStage, hal::PipelineError> {
        let mut code = self.shared.code.lock();
        if let Some((shader, cost)) = code.get(&stage.key) {
            return Ok(CompiledStage { shader, cost });
        }
        let dksh = self.shared.shaders.get(&stage.key).ok_or_else(|| {
            hal::PipelineError::Linkage(wgt_stage(naga_stage), format!("precompiled DKSH {} missing", stage.key))
        })?;
        let shader = code
            .load(&stage.key, dksh, naga_stage)
            .map_err(|error| hal::PipelineError::Linkage(wgt_stage(naga_stage), error))?;
        Ok(shader)
    }
}

pub(super) fn wgt_stage(e: naga::ShaderStage) -> wgt::ShaderStages {
    match e {
        naga::ShaderStage::Vertex => wgt::ShaderStages::VERTEX,
        naga::ShaderStage::Fragment => wgt::ShaderStages::FRAGMENT,
        _ => wgt::ShaderStages::COMPUTE,
    }
}
