use std::collections::BTreeMap;
use std::collections::BTreeSet;

use yu_gfx::CopyId;
use yu_gfx::LayerId;

use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::DeferredSnapshot;
use crate::wgpu::textures::RenderTarget;
use crate::wgpu::textures::targets::TargetSet;

impl TargetSet {
    pub fn defer_enabled(&self) -> bool {
        self.defer_enabled
    }

    pub fn set_defer_enabled(&mut self, enabled: bool) {
        self.defer_enabled = enabled;
    }

    pub(crate) fn defer_snapshot(&mut self, id: CopyId, snapshot: DeferredSnapshot) {
        self.snapshot_rev = self.snapshot_rev.wrapping_add(1);
        self.snapshots.remove(&id);
        self.snapshot_contents.remove(&id);
        self.deferred.insert(id, snapshot);
    }

    pub(crate) fn take_deferred(&mut self, id: CopyId) -> Option<DeferredSnapshot> {
        self.deferred.remove(&id)
    }

    pub(crate) fn deferred_snapshot(&self, id: CopyId) -> Option<&DeferredSnapshot> {
        self.deferred.get(&id)
    }

    pub fn deferred_ids(&self) -> Vec<CopyId> {
        self.deferred.keys().copied().collect()
    }

    pub(crate) fn take_snapshot_surfaces(&mut self, id: CopyId) -> LayerSurfaces {
        self.snapshot_surfaces.remove(&id).unwrap_or_default()
    }

    pub(crate) fn put_snapshot_surfaces(&mut self, id: CopyId, surfaces: LayerSurfaces) {
        self.snapshot_surfaces.insert(id, surfaces);
    }

    pub fn screen(&self) -> Option<&RenderTarget> {
        self.screen.as_ref()
    }

    pub fn scale(&self) -> Option<&RenderTarget> {
        self.scale.as_ref()
    }

    pub fn offscreen(&self, id: &LayerId) -> Option<&RenderTarget> {
        self.offscreen.get(id)
    }

    pub fn snapshot(&self, id: CopyId) -> Option<&std::rc::Rc<TexRef>> {
        self.snapshots.get(&id)
    }

    pub fn snapshot_content(&self, id: CopyId) -> Option<&Content> {
        self.snapshot_contents.get(&id)
    }

    pub(crate) fn is_offscreen_texture(&self, id: u64) -> bool {
        self.offscreen.values().any(|target| target.id == id)
    }

    pub(crate) fn holds_snapshot_texture(&self, id: u64) -> bool {
        self.snapshots.values().any(|tex| tex.id == id)
            || self.snapshot_contents.values().any(|content| content.tex.id == id)
            || self.deferred.values().any(|snap| snap.source.tex.id == id)
    }

    pub fn has_snapshot(&self, id: CopyId) -> bool {
        self.snapshots.contains_key(&id) || self.snapshot_contents.contains_key(&id) || self.deferred.contains_key(&id)
    }

    pub(crate) fn materialized_ids(&self) -> BTreeSet<CopyId> {
        self.snapshots
            .keys()
            .chain(self.snapshot_contents.keys())
            .chain(self.deferred.keys())
            .copied()
            .collect()
    }

    pub(crate) fn snapshot_rev(&self) -> u64 {
        self.snapshot_rev
    }

    pub(crate) fn snapshot_refs(&self) -> BTreeMap<CopyId, std::rc::Rc<TexRef>> {
        self.snapshots.clone()
    }

    pub fn set_snapshot(&mut self, id: CopyId, tex: std::rc::Rc<TexRef>) {
        self.snapshot_rev = self.snapshot_rev.wrapping_add(1);
        self.snapshots.insert(id, tex);
        self.snapshot_contents.remove(&id);
    }

    pub fn set_snapshot_content(&mut self, id: CopyId, content: Content) {
        self.snapshot_rev = self.snapshot_rev.wrapping_add(1);
        self.snapshot_contents.insert(id, content);
        self.snapshots.remove(&id);
    }

    pub fn prune_snapshots(
        &mut self,
        live: &std::collections::BTreeSet<CopyId>,
        pipelines: &mut crate::wgpu::pipelines::PipelineCache,
    ) {
        let stale: Vec<CopyId> = self
            .snapshots
            .keys()
            .chain(self.snapshot_contents.keys())
            .chain(self.deferred.keys())
            .filter(|id| !live.contains(id))
            .copied()
            .collect();
        for id in stale {
            if let Some(tex) = self.snapshots.remove(&id) {
                self.snapshot_rev = self.snapshot_rev.wrapping_add(1);

                pipelines.forget_texture(tex.id);
            }
            self.snapshot_contents.remove(&id);
            self.deferred.remove(&id);
        }
        self.snapshot_surfaces.retain(|id, _| live.contains(id));
    }

    pub fn clear_snapshots(&mut self, pipelines: &mut crate::wgpu::pipelines::PipelineCache) -> usize {
        self.snapshot_rev = self.snapshot_rev.wrapping_add(1);
        let removed = self.snapshots.len() + self.snapshot_contents.len() + self.deferred.len();
        for (_, target) in std::mem::take(&mut self.snapshots) {
            pipelines.forget_texture(target.id);
        }
        self.snapshot_contents.clear();
        self.snapshot_surfaces.clear();
        self.deferred.clear();
        removed
    }

    pub fn prune_offscreen(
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
            }
        }
    }

    pub fn clear_offscreen(&mut self, pipelines: &mut crate::wgpu::pipelines::PipelineCache) -> usize {
        let mut removed = self.offscreen.len();
        for (_, target) in std::mem::take(&mut self.offscreen) {
            pipelines.forget_texture(target.id);
        }
        for (_, target) in std::mem::take(&mut self.composites) {
            pipelines.forget_texture(target.id);
            removed += 1;
        }
        removed
    }
}
