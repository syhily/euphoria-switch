use super::*;

pub struct TargetSet {
    pub(super) screen: Option<RenderTarget>,
    pub(super) offscreen: BTreeMap<LayerId, RenderTarget>,

    pub(super) composites: BTreeMap<(LayerId, u8), RenderTarget>,

    pub(super) snapshots: BTreeMap<CopyId, std::rc::Rc<TexRef>>,

    pub(super) snapshot_rev: u64,

    pub(super) snapshot_contents: BTreeMap<CopyId, Content>,

    pub(super) snapshot_surfaces: BTreeMap<CopyId, LayerSurfaces>,

    pub(super) deferred: BTreeMap<CopyId, DeferredSnapshot>,

    pub(super) defer_enabled: bool,
    pub(super) scale: Option<RenderTarget>,
}

impl TargetSet {
    pub fn new() -> Self {
        Self {
            screen: None,
            offscreen: BTreeMap::new(),
            composites: BTreeMap::new(),
            snapshots: BTreeMap::new(),
            snapshot_rev: 0,
            snapshot_contents: BTreeMap::new(),
            snapshot_surfaces: BTreeMap::new(),
            deferred: BTreeMap::new(),

            defer_enabled: false,
            scale: None,
        }
    }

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
            || self
                .snapshot_contents
                .values()
                .any(|content| content.tex.id == id)
            || self.deferred.values().any(|snap| snap.source.tex.id == id)
    }

    pub fn has_snapshot(&self, id: CopyId) -> bool {
        self.snapshots.contains_key(&id)
            || self.snapshot_contents.contains_key(&id)
            || self.deferred.contains_key(&id)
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

    pub fn offscreen_count(&self) -> usize {
        self.offscreen.len()
    }

    pub fn snapshot_count(&self) -> usize {
        self.snapshots.len() + self.deferred.len()
    }

    pub fn view_by_id(&self, id: u64) -> Option<&wgpu::TextureView> {
        if let Some(target) = &self.screen {
            if target.id == id {
                return Some(&target.view);
            }
        }
        for target in self.offscreen.values().chain(self.composites.values()) {
            if target.id == id {
                return Some(&target.view);
            }
        }
        for target in self.snapshots.values() {
            if target.id == id {
                return Some(&target.view);
            }
        }
        None
    }

    pub fn texture_by_id(&self, id: u64) -> Option<&wgpu::Texture> {
        if let Some(target) = &self.screen {
            if target.id == id {
                return Some(&target.texture);
            }
        }
        for target in self.offscreen.values().chain(self.composites.values()) {
            if target.id == id {
                return Some(&target.texture);
            }
        }
        for target in self.snapshots.values() {
            if target.id == id {
                return Some(&target.texture);
            }
        }
        None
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

    pub fn clear_snapshots(
        &mut self,
        pipelines: &mut crate::wgpu::pipelines::PipelineCache,
    ) -> usize {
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

    pub fn clear_offscreen(
        &mut self,
        pipelines: &mut crate::wgpu::pipelines::PipelineCache,
    ) -> usize {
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

    pub fn ensure_screen(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        pipelines: &mut crate::wgpu::pipelines::PipelineCache,
    ) -> Result<&RenderTarget, Diag> {
        let reusable = self
            .screen
            .as_ref()
            .is_some_and(|t| t.width == width && t.height == height);
        if !reusable {
            if let Some(old) = self.screen.take() {
                pipelines.forget_texture(old.id);
            }
            let target = create_target(ctx, width, height, "screen")?;
            self.screen = Some(target);
        }
        Ok(self.screen.as_ref().expect("screen target set above"))
    }

    pub fn ensure_scale(
        &mut self,
        ctx: &GpuContext,
        width: u32,
        height: u32,
        pipelines: &mut crate::wgpu::pipelines::PipelineCache,
    ) -> Result<&RenderTarget, Diag> {
        let reusable = self
            .scale
            .as_ref()
            .is_some_and(|t| t.width == width && t.height == height);
        if !reusable {
            if let Some(old) = self.scale.take() {
                pipelines.forget_texture(old.id);
            }
            let target = create_target(ctx, width, height, "display scale")?;
            self.scale = Some(target);
        }
        Ok(self.scale.as_ref().expect("scale target set above"))
    }

    pub fn ensure_offscreen(
        &mut self,
        ctx: &GpuContext,
        id: &LayerId,
        width: u32,
        height: u32,
        pipelines: &mut crate::wgpu::pipelines::PipelineCache,
    ) -> Result<&RenderTarget, Diag> {
        let reusable = self
            .offscreen
            .get(id)
            .is_some_and(|t| t.width == width && t.height == height);
        if !reusable {
            if !self.budget_ok(width, height) {
                return Err(Diag::fatal(code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail("group offscreen target over budget"));
            }
            if let Some(old) = self.offscreen.remove(id) {
                pipelines.forget_texture(old.id);
            }
            let target = create_target(ctx, width, height, "offscreen group")?;
            self.offscreen.insert(id.clone(), target);
        }
        Ok(self.offscreen.get(id).expect("offscreen target set above"))
    }

    pub fn ensure_composite(
        &mut self,
        ctx: &GpuContext,
        id: &LayerId,
        slot: u8,
        width: u32,
        height: u32,
        pipelines: &mut crate::wgpu::pipelines::PipelineCache,
    ) -> Result<&RenderTarget, Diag> {
        let key = (id.clone(), slot);
        let reusable = self
            .composites
            .get(&key)
            .is_some_and(|t| t.width == width && t.height == height);
        if !reusable {
            if !self.budget_ok(width, height) {
                return Err(Diag::fatal(code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail("layer composite target over budget"));
            }
            if let Some(old) = self.composites.remove(&key) {
                pipelines.forget_texture(old.id);
            }
            let target = create_target(ctx, width, height, "layer composite")?;
            self.composites.insert(key.clone(), target);
        }
        Ok(self
            .composites
            .get(&key)
            .expect("composite target set above"))
    }

    pub fn resource_counts(&self) -> (usize, usize, usize) {
        (
            self.composites.len(),
            self.offscreen.len(),
            self.snapshots.len(),
        )
    }

    pub fn live_texture_ids(&self, out: &mut BTreeSet<u64>) {
        self.visit_textures(&mut |id, _| {
            out.insert(id);
        });
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for target in self
            .screen
            .iter()
            .chain(self.offscreen.values())
            .chain(self.composites.values())
            .chain(self.scale.iter())
        {
            visit(
                target.id,
                target.width as usize * target.height as usize * 4,
            );
        }
        for tex in self
            .snapshots
            .values()
            .chain(self.snapshot_contents.values().map(|c| &c.tex))
            .chain(self.deferred.values().map(|s| &s.source.tex))
        {
            visit(tex.id, tex.bytes());
        }
        for surfaces in self.snapshot_surfaces.values() {
            surfaces.visit_textures(visit);
        }
    }

    pub fn composite_count(&self) -> usize {
        self.composites.len()
    }

    pub fn allocated_bytes(&self) -> usize {
        let mut total = 0usize;
        for target in self
            .screen
            .iter()
            .chain(self.offscreen.values())
            .chain(self.composites.values())
            .chain(self.scale.iter())
        {
            total += (target.width as usize) * (target.height as usize) * 4;
        }
        for target in self.snapshots.values() {
            total += target.bytes();
        }
        total
    }

    pub(super) fn budget_ok(&self, width: u32, height: u32) -> bool {
        let bytes = (width as usize) * (height as usize) * 4;
        bytes <= MAX_TARGET_BYTES && self.allocated_bytes() + bytes <= MAX_TOTAL_TARGET_BYTES
    }

    pub fn prune_composites(
        &mut self,
        live: &rustc_hash::FxHashSet<&LayerId>,
        pipelines: &mut crate::wgpu::pipelines::PipelineCache,
    ) {
        let stale: Vec<(LayerId, u8)> = self
            .composites
            .keys()
            .filter(|(id, _)| !live.contains(id))
            .cloned()
            .collect();
        for key in stale {
            if let Some(target) = self.composites.remove(&key) {
                pipelines.forget_texture(target.id);
            }
        }
        if self.composites.len() > COMPOSITE_TARGET_CAP {
            for (_, target) in std::mem::take(&mut self.composites) {
                pipelines.forget_texture(target.id);
            }
        }
    }
}

impl Default for TargetSet {
    fn default() -> Self {
        Self::new()
    }
}
