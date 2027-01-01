use yu_diag::Boundary;
use yu_diag::Diag;
use yu_shader::plan::Program;
use yu_shader::plan::program_spec;

use crate::wgpu::device::code;
use crate::wgpu::pipelines::GroupRef;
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
        self.forget_textures(&[texture_id]);
    }

    pub(super) fn index_group(&mut self, ids: impl IntoIterator<Item = u64>, key: GroupRef) {
        for id in ids.into_iter().filter(|id| *id != 0) {
            self.texture_refs.entry(id).or_default().push(key.clone());
        }
    }

    pub(super) fn forget_evicted(&mut self, evicted: impl IntoIterator<Item = GroupRef>) {
        for key in evicted {
            self.drop_group(&key);
        }
    }

    fn drop_group(&mut self, key: &GroupRef) {
        let ids: Vec<u64> = match key {
            GroupRef::Bind(texture, filter) => {
                self.bind_groups.remove(&(*texture, *filter));
                vec![*texture]
            }
            GroupRef::Param(param) => {
                self.param_groups.remove(param);
                param.1.to_vec()
            }
            GroupRef::Scale(texture, program, params) => {
                self.scale_groups.remove(&(*texture, *program, *params));
                vec![*texture]
            }
        };
        for id in ids {
            if let Some(refs) = self.texture_refs.get_mut(&id) {
                refs.retain(|other| other != key);
                if refs.is_empty() {
                    self.texture_refs.remove(&id);
                }
            }
        }
    }

    pub(crate) fn forget_textures(&mut self, ids: &[u64]) {
        for id in ids {
            if let Some(refs) = self.texture_refs.remove(id) {
                for key in refs {
                    self.drop_group(&key);
                }
            }
        }
    }

    pub(crate) fn audit_groups(&self, live: &std::collections::BTreeSet<u64>) -> Vec<(u64, &'static str)> {
        let mut offenders = Vec::new();
        let mut note = |id: u64, cache: &'static str| {
            if id != 0 && !live.contains(&id) {
                offenders.push((id, cache));
            }
        };
        for ((id, _), _) in self.bind_groups.iter() {
            note(*id, "bind_groups");
        }
        for ((_, ids, _), _) in self.param_groups.iter() {
            for id in ids {
                note(*id, "param_groups");
            }
        }
        for ((id, _, _), _) in self.scale_groups.iter() {
            note(*id, "scale_groups");
        }
        offenders
    }

    pub(crate) fn uniform_bytes(&self) -> usize {
        self.param_groups.len() * 48
            + self.paint_groups.len() * 16
            + self.tint_bind_groups.len() * 16
            + self.bind_groups.len() * 64
            + self.scale_groups.len() * 64
    }

    pub(crate) fn holds_texture(&self, id: u64) -> Vec<&'static str> {
        let mut holders = Vec::new();
        if self.bind_groups.iter().any(|((texture, _), _)| *texture == id) {
            holders.push("pipelines.bind_groups");
        }
        if self.param_groups.iter().any(|((_, ids, _), _)| ids.contains(&id)) {
            holders.push("pipelines.param_groups");
        }
        if self.scale_groups.iter().any(|((texture, _, _), _)| *texture == id) {
            holders.push("pipelines.scale_groups");
        }
        holders
    }

    pub(crate) fn bind_group_count(&self) -> usize {
        self.bind_groups.len()
    }

    pub(crate) fn clear_runtime_groups(&mut self) {
        self.texture_refs.clear();
        self.param_groups.clear();
        self.bind_groups.clear();
        self.scale_groups.clear();
        self.paint_groups.clear();
    }
}
