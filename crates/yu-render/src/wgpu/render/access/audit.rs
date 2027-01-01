use crate::wgpu::WgpuRenderer;

impl WgpuRenderer {
    #[must_use]
    pub fn pinned_groups(&self) -> usize {
        let mut live = std::collections::BTreeSet::new();
        self.gpu.surfaces.live_texture_ids(&mut live);
        self.gpu.targets.live_texture_ids(&mut live);
        self.gpu.gpu_textures.live_texture_ids(&mut live);
        self.source_text_uploads.live_texture_ids(&mut live);
        self.text_uploads.live_texture_ids(&mut live);
        self.text_gpu.borrow().live_texture_ids(&mut live);
        if let Some(shared) = &self.surface_sink {
            shared.borrow().live_texture_ids(&mut live);
        }
        let mut offenders = self.gpu.pipelines.audit_groups(&live);
        if let Some(composer) = &self.exact_composer {
            offenders.extend(composer.audit_groups(&live));
        }
        offenders.len()
            + self
                .surface_sink
                .as_ref()
                .map_or(0, |shared| shared.borrow().pinned_groups())
    }

    pub fn audit_bind_groups(&self) -> Vec<(u64, &'static str)> {
        let mut live = std::collections::BTreeSet::new();
        self.gpu.surfaces.live_texture_ids(&mut live);
        self.gpu.targets.live_texture_ids(&mut live);
        self.gpu.gpu_textures.live_texture_ids(&mut live);
        self.source_text_uploads.live_texture_ids(&mut live);
        self.text_uploads.live_texture_ids(&mut live);
        self.text_gpu.borrow().live_texture_ids(&mut live);
        let mut offenders = self.gpu.pipelines.audit_groups(&live);
        if let Some(composer) = &self.exact_composer {
            offenders.extend(composer.audit_groups(&live));
        }
        if let Some(shared) = &self.surface_sink {
            offenders.extend(shared.borrow().audit_groups());
        }
        offenders.sort_unstable();
        offenders.dedup();
        offenders
    }

    pub(crate) fn forget_retired(&mut self, ids: &[u64]) {
        self.gpu.pipelines.forget_textures(ids);
        if let Some(composer) = &self.exact_composer {
            composer.forget_textures(ids);
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn audit_live_groups(&self) {
        let mut offenders = self.gpu.pipelines.audit_groups(&self.live_tex_scratch);
        if let Some(composer) = &self.exact_composer {
            offenders.extend(composer.audit_groups(&self.live_tex_scratch));
        }
        if !offenders.is_empty() {
            log::warn!(
                target: "yu-render",
                "[wgpu] {} bind group(s) still reference retired textures: {offenders:?}",
                offenders.len()
            );
        }
    }
}
