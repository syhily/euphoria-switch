use yu_diag::Boundary;
use yu_diag::Diag;
use yu_shader::plan::Program;
use yu_shader::plan::program_spec;

use crate::wgpu::device::code;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::pipelines::program::ProgramResources;

impl PipelineCache {
    pub(crate) fn pipelines(&self) -> usize {
        self.renders.len()
    }

    pub(crate) fn render(&self, key: RenderKey) -> Option<&wgpu::RenderPipeline> {
        self.renders.get(&key.canonical())
    }

    pub(super) fn resources(&self, program: Program) -> Result<&ProgramResources, Diag> {
        self.programs.get(&program).ok_or_else(|| {
            Diag::fatal(code::PIPELINE, Boundary::Platform).with_detail(format!(
                "the {} program has no pipeline resources",
                program_spec(program).name
            ))
        })
    }

    pub(crate) fn group_layout(&self, program: Program, index: usize) -> Result<&wgpu::BindGroupLayout, Diag> {
        self.resources(program)?.group_layouts.get(index).ok_or_else(|| {
            Diag::fatal(code::BIND_GROUP, Boundary::Platform).with_detail(format!(
                "the {} program has no bind group {index}",
                program_spec(program).name
            ))
        })
    }

    pub(crate) fn forget_texture(&mut self, texture_id: u64) {
        self.param_groups.retain(|(_, ids, _), _| !ids.contains(&texture_id));
        self.bind_groups.retain(|(id, _), _| *id != texture_id);
        self.scale_groups.retain(|(id, _, _), _| *id != texture_id);
    }

    pub(crate) fn retain_textures(&mut self, live: &std::collections::BTreeSet<u64>) {
        self.param_groups
            .retain(|(_, ids, _), _| ids.iter().all(|id| *id == 0 || live.contains(id)));
        self.bind_groups.retain(|(id, _), _| live.contains(id));
        self.scale_groups.retain(|(id, _, _), _| live.contains(id));
    }

    pub(crate) fn bind_group_count(&self) -> usize {
        self.bind_groups.len()
    }

    pub(crate) fn clear_runtime_groups(&mut self) {
        self.param_groups.clear();
        self.bind_groups.clear();
        self.scale_groups.clear();
        self.paint_groups.clear();
    }
}
