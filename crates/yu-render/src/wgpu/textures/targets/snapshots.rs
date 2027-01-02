use yu_gfx::CopyId;
use yu_gfx::HoldKind;
use yu_gfx::LayerId;

use crate::wgpu::textures::RenderTarget;
use crate::wgpu::textures::targets::TargetSet;

impl TargetSet {
    pub fn screen(&self) -> Option<&RenderTarget> {
        self.screen.as_ref()
    }

    pub(crate) fn offscreen(&self, id: &LayerId) -> Option<&RenderTarget> {
        self.offscreen.get(id)
    }

    pub fn snapshot(&self, id: CopyId) -> Option<&crate::wgpu::surfaces::GpuPixels> {
        self.snapshots.get(&id)
    }

    #[track_caller]
    pub fn snapshot_shared(&self, id: CopyId, kind: HoldKind) -> Option<crate::wgpu::surfaces::GpuPixels> {
        let tex = self.snapshots.get(&id)?;
        Some(tex.share_as(kind))
    }

    pub(crate) fn holds_snapshot_texture(&self, id: u64) -> bool {
        self.snapshots.values().any(|tex| tex.id == id)
    }

    pub fn has_snapshot(&self, id: CopyId) -> bool {
        self.snapshots.contains_key(&id)
    }

    pub(crate) fn snapshot_refs(&self) -> Vec<(CopyId, crate::wgpu::surfaces::GpuPixels)> {
        self.snapshots.iter().map(|(id, tex)| (*id, tex.share())).collect()
    }

    pub(crate) fn snapshot_is(&self, id: CopyId, surface: &yu_gfx::FrozenSurface) -> bool {
        self.snapshot_sources.get(&id) == Some(&surface.storage_identity())
    }

    pub(crate) fn bind_snapshot_source(&mut self, id: CopyId, surface: &yu_gfx::FrozenSurface) {
        self.snapshot_sources.insert(id, surface.storage_identity());
    }

    pub(crate) fn set_snapshot(&mut self, id: CopyId, tex: crate::wgpu::surfaces::GpuPixels) {
        self.snapshots.insert(id, tex);
    }

    pub(crate) fn prune_snapshots(
        &mut self,
        live: &std::collections::BTreeSet<CopyId>,
        pipelines: &mut crate::wgpu::pipelines::PipelineCache,
    ) {
        let stale: Vec<CopyId> = self.snapshots.keys().filter(|id| !live.contains(id)).copied().collect();
        for id in stale {
            if let Some(tex) = self.snapshots.remove(&id) {
                pipelines.forget_texture(tex.id);
                self.retired.push(tex.id);
            }
            self.snapshot_sources.remove(&id);
        }
    }

    pub(crate) fn clear_snapshots(&mut self, pipelines: &mut crate::wgpu::pipelines::PipelineCache) -> usize {
        let removed = self.snapshots.len();
        for (_, target) in std::mem::take(&mut self.snapshots) {
            pipelines.forget_texture(target.id);
            self.retired.push(target.id);
        }
        self.snapshot_sources.clear();
        removed
    }

    pub(crate) fn prune_offscreen(
        &mut self,
        live: &std::collections::BTreeSet<LayerId>,
        pipelines: &mut crate::wgpu::pipelines::PipelineCache,
    ) {
        let stale: Vec<LayerId> = self
            .offscreen
            .keys()
            .filter(|id| !live.contains(*id))
            .cloned()
            .collect();
        for id in stale {
            if let Some(target) = self.offscreen.remove(&id) {
                pipelines.forget_texture(target.id);
                self.retired.push(target.id);
            }
        }
    }

    pub(crate) fn clear_offscreen(&mut self, pipelines: &mut crate::wgpu::pipelines::PipelineCache) -> usize {
        let removed = self.offscreen.len();
        for (_, target) in std::mem::take(&mut self.offscreen) {
            pipelines.forget_texture(target.id);
            self.retired.push(target.id);
        }
        removed
    }
}
