use crate::wgpu::WgpuRenderer;

impl WgpuRenderer {
    pub(crate) fn owned_texture_ids(&self) -> std::collections::BTreeSet<u64> {
        let mut live = crate::wgpu::surfaces::gpu_pixel_live_ids();
        {
            let mut park = |id: u64, _: usize| {
                live.insert(id);
            };
            self.gpu.targets.parked_textures(&mut park);
            self.text_gpu.borrow().parked_textures(&mut park);
            if let Some(composer) = &self.exact_composer {
                composer.parked_textures(&mut park);
            }
            if let Some(shared) = &self.surface_sink {
                shared.borrow().parked_textures(&mut park);
            }
        }
        self.gpu.surfaces.idle_ids(&mut live);
        if let Some(shared) = &self.surface_sink {
            shared.borrow().surfaces.idle_ids(&mut live);
        }
        live
    }

    fn offenders(&self, live: &std::collections::BTreeSet<u64>) -> Vec<(u64, &'static str)> {
        let mut offenders = self.gpu.pipelines.audit_groups(live);
        if let Some(composer) = &self.exact_composer {
            offenders.extend(composer.audit_groups(live));
        }
        if let Some(shared) = &self.surface_sink {
            offenders.extend(shared.borrow().audit_groups(live));
        }
        offenders.sort_unstable();
        offenders.dedup();
        offenders
    }

    #[must_use]
    pub fn pinned_groups(&self) -> usize {
        let live = self.owned_texture_ids();
        self.offenders(&live).len()
    }

    pub fn audit_bind_groups(&self) -> Vec<(u64, &'static str)> {
        let live = self.owned_texture_ids();
        self.offenders(&live)
    }

    pub(crate) fn forget_retired(&mut self, ids: &[u64]) {
        self.gpu.pipelines.forget_textures(ids);
        if let Some(composer) = &self.exact_composer {
            composer.forget_textures(ids);
        }
    }

    #[cfg(debug_assertions)]
    pub(crate) fn audit_live_groups(&self, live: &std::collections::BTreeSet<u64>) {
        let mut offenders = self.gpu.pipelines.audit_groups(live);
        if let Some(composer) = &self.exact_composer {
            offenders.extend(composer.audit_groups(live));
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
