mod snapshots;

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use yu_diag::Diag;
use yu_gfx::CopyId;
use yu_gfx::LayerId;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::COMPOSITE_TARGET_CAP;
use crate::wgpu::textures::DeferredSnapshot;
use crate::wgpu::textures::MAX_TARGET_BYTES;
use crate::wgpu::textures::MAX_TOTAL_TARGET_BYTES;
use crate::wgpu::textures::RenderTarget;
use crate::wgpu::textures::create_target;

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
        Ok(self.composites.get(&key).expect("composite target set above"))
    }

    pub fn resource_counts(&self) -> (usize, usize, usize) {
        (self.composites.len(), self.offscreen.len(), self.snapshots.len())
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
            visit(target.id, target.width as usize * target.height as usize * 4);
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
