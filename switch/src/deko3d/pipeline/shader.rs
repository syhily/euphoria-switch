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
        let dksh = load_precompiled(&stage.key).ok_or_else(|| {
            let message = format!("precompiled DKSH {} missing (romfs:/shaders/manifest.tsv)", stage.key);
            log::error!("{message}");
            hal::PipelineError::Linkage(wgt_stage(naga_stage), message)
        })?;
        let shader = self
            .shared
            .code
            .lock()
            .load(&stage.key, &dksh)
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
