mod snapshots;

use std::collections::BTreeMap;
use std::collections::BTreeSet;

use yu_diag::Diag;
use yu_gfx::CopyId;
use yu_gfx::LayerId;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::MAX_TARGET_BYTES;
use crate::wgpu::textures::RenderTarget;
use crate::wgpu::textures::create_target;
use crate::wgpu::textures::total_target_budget;

pub struct TargetSet {
    pub(super) screen: Option<RenderTarget>,
    pub(super) offscreen: BTreeMap<LayerId, RenderTarget>,
    pub(super) snapshots: BTreeMap<CopyId, std::rc::Rc<TexRef>>,
    pub(super) snapshot_sources: BTreeMap<CopyId, usize>,
    pub(super) scale: Option<RenderTarget>,
    pub(super) retired: Vec<u64>,
}

impl TargetSet {
    pub fn new() -> Self {
        Self {
            screen: None,
            offscreen: BTreeMap::new(),
            snapshots: BTreeMap::new(),
            snapshot_sources: BTreeMap::new(),
            scale: None,
            retired: Vec::new(),
        }
    }

    pub(crate) fn snapshot_count(&self) -> usize {
        self.snapshots.len()
    }

    pub(crate) fn view_by_id(&self, id: u64) -> Option<&wgpu::TextureView> {
        if let Some(target) = &self.screen
            && target.id == id
        {
            return Some(&target.view);
        }
        for target in self.offscreen.values() {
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

    pub(crate) fn texture_by_id(&self, id: u64) -> Option<&wgpu::Texture> {
        if let Some(target) = &self.screen
            && target.id == id
        {
            return Some(&target.texture);
        }
        for target in self.offscreen.values() {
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

    pub(crate) fn ensure_screen(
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
                self.retired.push(old.id);
            }
            let target = create_target(ctx, width, height, "screen")?;
            self.screen = Some(target);
        }
        Ok(self.screen.as_ref().expect("screen target set above"))
    }

    pub(crate) fn ensure_scale(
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
                self.retired.push(old.id);
            }
            let target = create_target(ctx, width, height, "display scale")?;
            self.scale = Some(target);
        }
        Ok(self.scale.as_ref().expect("scale target set above"))
    }

    pub(crate) fn ensure_offscreen(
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
            let bytes = (width as usize).saturating_mul(height as usize).saturating_mul(4);
            if bytes > MAX_TARGET_BYTES {
                return Err(Diag::recoverable(code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail("group offscreen target exceeds single-target byte budget"));
            }
            let mut over = !self.budget_ok(Some(id), width, height);
            if over {
                over = !self.budget_ok(Some(id), width, height);
            }
            if over {
                return Err(Diag::recoverable(code::TARGET, yu_diag::Boundary::Platform)
                    .with_detail("group offscreen target over budget"));
            }
            if let Some(old) = self.offscreen.remove(id) {
                pipelines.forget_texture(old.id);
                self.retired.push(old.id);
            }
            let target = create_target(ctx, width, height, "offscreen group")?;
            self.offscreen.insert(id.clone(), target);
        }
        Ok(self.offscreen.get(id).expect("offscreen target set above"))
    }

    pub(crate) fn live_texture_ids(&self, out: &mut BTreeSet<u64>) {
        self.visit_textures(&mut |id, _| {
            out.insert(id);
        });
    }

    pub(crate) fn visit_textures(&self, visit: &mut impl FnMut(u64, usize)) {
        for target in self
            .screen
            .iter()
            .chain(self.offscreen.values())
            .chain(self.scale.iter())
        {
            visit(target.id, target.width as usize * target.height as usize * 4);
        }
        for tex in self.snapshots.values() {
            visit(tex.id, tex.bytes());
        }
    }

    pub(crate) fn allocated_bytes(&self) -> usize {
        let mut seen = BTreeSet::new();
        let mut total = 0usize;
        self.visit_textures(&mut |id, bytes| {
            if seen.insert(id) {
                total = total.saturating_add(bytes);
            }
        });
        total
    }

    fn budget_ok(&self, replacing: Option<&LayerId>, width: u32, height: u32) -> bool {
        let bytes = (width as usize).saturating_mul(height as usize).saturating_mul(4);
        let old_bytes = replacing.and_then(|id| self.offscreen.get(id)).map_or(0, |t| {
            (t.width as usize).saturating_mul(t.height as usize).saturating_mul(4)
        });
        let base = self.allocated_bytes().saturating_sub(old_bytes);
        bytes <= MAX_TARGET_BYTES && base.saturating_add(bytes) <= total_target_budget()
    }

    pub(crate) fn total_budget_bytes(&self) -> usize {
        total_target_budget()
    }

    pub(crate) fn holds_texture(&self, id: u64) -> bool {
        self.view_by_id(id).is_some()
    }

    pub(crate) fn take_retired(&mut self) -> Vec<u64> {
        std::mem::take(&mut self.retired)
    }
}

impl Default for TargetSet {
    fn default() -> Self {
        Self::new()
    }
}
