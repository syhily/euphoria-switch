mod composite;

use std::collections::BTreeSet;
use std::collections::HashMap;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::HoldKind;

use crate::wgpu::GpuResources;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::content::crop_texture;
use crate::wgpu::frame::passes::FramePlan;
use crate::wgpu::frame::passes::PaintCmd;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::frame::passes::QuadRectU32;
use crate::wgpu::frame::passes::SurfaceWrites;
use crate::wgpu::frame::passes::push_quad;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::pipelines::RenderKey;
use crate::wgpu::surfaces::GpuPixels;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

type SubCropKey = (u64, u32, u32, u32, u32);
struct FrozenPreparer<'a, 'w> {
    ctx: &'a GpuContext,
    gpu: &'a mut TextureCache,
    pipelines: &'a mut PipelineCache,
    targets: &'a mut TargetSet,
    surfaces: &'a mut LayerSurfaces,
    writes: &'a mut SurfaceWrites<'w>,
    sources: HashMap<usize, GpuPixels>,
    crops: HashMap<SubCropKey, GpuPixels>,
    preparing: BTreeSet<usize>,
    exact_compute: bool,
}
pub(in crate::wgpu) fn prepare_frozen(
    resources: &mut GpuResources,
    frame: &CompositorFrame,
    exact_compute: bool,
    prepared: &mut Vec<(CopyId, GpuPixels)>,
) -> Result<FramePlan, Diag> {
    let GpuResources {
        ctx,
        pipelines,
        gpu_textures: gpu,
        targets,
        surfaces,
    } = resources;
    let mut live: BTreeSet<CopyId> = frame
        .layers
        .iter()
        .filter_map(|layer| match &layer.texture {
            yu_gfx::TextureRef::Snapshot(id) => Some(*id),
            _ => None,
        })
        .collect();
    for op in frame.passes.iter().flat_map(|pass| pass.ops.iter()) {
        let textures: Vec<&yu_gfx::TextureRef> = match op {
            yu_gfx::Op::Layer(layer) => vec![&layer.texture],
            yu_gfx::Op::Group(group) => vec![&group.layer.texture],
            yu_gfx::Op::Transition(transition) => {
                let mut sources = vec![&transition.from];
                sources.extend(transition.to.iter());
                sources.extend(transition.to_base.iter());
                sources
            }
            yu_gfx::Op::Mask(mask) => vec![&mask.layer.texture],
        };
        for texture in textures {
            if let yu_gfx::TextureRef::Snapshot(id) = texture {
                live.insert(*id);
            }
        }
    }
    targets.prune_snapshots(&live, pipelines);
    surfaces.begin_frame(frame.frame);
    let mut plan = FramePlan::default();
    let mut keepalive = rustc_hash::FxHashMap::default();
    {
        let mut writes = SurfaceWrites {
            passes: &mut plan.passes,
            vertices: &mut plan.vertices,
            views: &mut plan.views,
            textures: &mut plan.textures,
            keepalive: &mut keepalive,
        };
        let mut prep = FrozenPreparer {
            ctx,
            gpu,
            pipelines,
            targets,
            surfaces,
            writes: &mut writes,
            sources: HashMap::new(),
            crops: HashMap::new(),
            preparing: BTreeSet::new(),
            exact_compute,
        };
        prep.prepare_frame_snapshots(frame, &live, prepared)?;
    }
    Ok(plan)
}
impl FrozenPreparer<'_, '_> {
    fn prepare_frame_snapshots(
        &mut self,
        frame: &CompositorFrame,
        live: &BTreeSet<CopyId>,
        prepared: &mut Vec<(CopyId, GpuPixels)>,
    ) -> Result<(), Diag> {
        for (&id, surface) in &frame.frozen_pixels {
            if !live.contains(&id) || self.targets.snapshot_is(id, surface) {
                continue;
            }
            surface.note_read();
            self.targets.bind_snapshot_source(id, surface);
            match surface {
                yu_gfx::FrozenSurface::Asset(asset) => {
                    if let Some(tex) = self.prepare_asset(id, asset)? {
                        prepared.push((id, tex));
                    }
                }
                yu_gfx::FrozenSurface::Fill(fill) => {
                    if let Some(tex) = self.prepare_snapshot_fill(id, fill)? {
                        prepared.push((id, tex));
                    }
                }
            }
        }
        Ok(())
    }

    fn prepare_asset(&mut self, id: CopyId, asset: &yu_gfx::FrozenAsset) -> Result<Option<GpuPixels>, Diag> {
        if let Some(source) = self.prepare_deferred_asset(asset)? {
            if asset.is_full() {
                return Ok(Some(source));
            }
            let (origin, size) = asset.region();
            let canvas = asset.canvas();
            let tex = self.crop_cached(
                &source,
                (canvas.width, canvas.height),
                origin,
                (size.width, size.height),
            )?;
            return Ok(Some(tex));
        }
        let source = self.source_tex(asset)?;
        if asset.is_full() {
            self.targets.set_snapshot(id, source);
            return Ok(None);
        }
        let (origin, size) = asset.region();
        let canvas = asset.canvas();
        let tex = self.crop_cached(
            &source,
            (canvas.width, canvas.height),
            origin,
            (size.width, size.height),
        )?;
        Ok(Some(tex))
    }

    fn source_tex(&mut self, asset: &yu_gfx::FrozenAsset) -> Result<GpuPixels, Diag> {
        Ok(match self.sources.entry(asset.storage_identity()) {
            std::collections::hash_map::Entry::Occupied(entry) => entry.get().share_as(HoldKind::Cache),
            std::collections::hash_map::Entry::Vacant(entry) => entry
                .insert(self.gpu.frozen_asset(self.ctx, asset)?)
                .share_as(HoldKind::Cache),
        })
    }

    fn crop_cached(
        &mut self,
        source: &GpuPixels,
        out_wh: (u32, u32),
        origin: (u32, u32),
        size: (u32, u32),
    ) -> Result<GpuPixels, Diag> {
        let key = (source.id, origin.0, origin.1, size.0, size.1);
        if let Some(tex) = self.crops.get(&key) {
            return Ok(tex.share_as(HoldKind::Cache));
        }
        let tex = crop_texture(self.ctx, self.surfaces, self.writes, source, out_wh, origin, size)?;
        self.crops.insert(key, tex.share_as(HoldKind::Cache));
        Ok(tex)
    }

    fn prepare_snapshot_fill(&mut self, id: CopyId, fill: &yu_gfx::FrozenFill) -> Result<Option<GpuPixels>, Diag> {
        let (width, height) = (fill.canvas.width, fill.canvas.height);
        if fill.covered == fill.canvas && (width, height) == (1, 1) {
            let tex = self.gpu.ensure_solid_color(self.ctx, fill.rgba)?;
            self.targets.set_snapshot(
                id,
                self.gpu.shared(tex, HoldKind::Snapshot).expect("solid color texture"),
            );
            return Ok(None);
        }
        let out = self
            .surfaces
            .acquire(self.ctx, width.max(1), height.max(1), "frozen fill")?;
        self.writes.remember(&out);
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };
        let color = fill.rgba.map(|v| f32::from(v) / 255.0);
        if fill.covered == fill.canvas {
            pass.clear_colors.push((out.id, color));
        } else {
            if fill.padding == [0; 4] {
                pass.clear_targets.push(out.id);
            } else {
                let padding = fill.padding.map(|v| f32::from(v) / 255.0);
                pass.clear_colors.push((out.id, padding));
            }
            self.pipelines
                .ensure_render(self.ctx, RenderKey::Paint { alpha_only: false })?;
            self.pipelines.ensure_paint_bind_group(self.ctx, false, color)?;
            let first_vertex = self.writes.vertices.len() as u32;
            push_quad(
                self.writes.vertices,
                width.max(1),
                height.max(1),
                QuadRectU32 {
                    x: 0.0,
                    y: 0.0,
                    width: fill.covered.width,
                    height: fill.covered.height,
                    alpha: 1.0,
                },
            );
            pass.paints.push(PaintCmd {
                target_id: out.id,
                alpha_only: false,
                color: color.map(f32::to_bits),
                first_vertex,
            });
        }
        self.writes.passes.push(pass);
        self.surfaces.stats_mut().surface_passes += 1;
        Ok(Some(out))
    }

    fn prepare_deferred_asset(&mut self, asset: &yu_gfx::FrozenAsset) -> Result<Option<GpuPixels>, Diag> {
        if !self.exact_compute {
            return Ok(None);
        }
        if let Some(cached) = self.gpu.cached_frozen(asset) {
            return Ok(Some(cached));
        }
        let Some(spec) = asset.unmaterialized_composite_plan() else {
            return Ok(None);
        };
        let key = asset.storage_identity();
        if !self.preparing.insert(key) {
            return Ok(None);
        }
        let result = self.build_gpu_composite(&spec);
        self.preparing.remove(&key);
        if let Ok(Some(tex)) = &result {
            self.gpu.insert_frozen_gpu(asset, tex);
        }
        result
    }

    fn layer_source_tex(
        &mut self,
        layer: &yu_gfx::surface::composite::GpuCompositeLayer,
    ) -> Result<Option<(GpuPixels, bool)>, Diag> {
        if let Some(rgba) = layer.solid {
            let id = self.gpu.ensure_solid_color(self.ctx, rgba)?;
            let Some(tex) = self.gpu.shared(id, HoldKind::Transient) else {
                return Ok(None);
            };
            self.writes.remember(&tex);
            return Ok(Some((tex, true)));
        }
        if let Some(fc) = &layer.fill_canvas {
            let (width, height) = (layer.width, layer.height);
            let out = self
                .surfaces
                .acquire(self.ctx, width.max(1), height.max(1), "frozen canvas fill")?;
            self.writes.remember(&out);
            let padding = fc.padding.map(|v| f32::from(v) / 255.0);
            let rgba = fc.rgba.map(|v| f32::from(v) / 255.0);
            let mut clear_pass = PlannedPass {
                target: Some(PlannedTarget::Commands),
                ..PlannedPass::default()
            };
            clear_pass.clear_colors.push((out.id, padding));
            self.writes.passes.push(clear_pass);
            let cw = fc.covered.width.min(width);
            let ch = fc.covered.height.min(height);
            if cw > 0 && ch > 0 {
                self.pipelines
                    .ensure_render(self.ctx, RenderKey::Paint { alpha_only: false })?;
                self.pipelines.ensure_paint_bind_group(self.ctx, false, rgba)?;
                let first_vertex = self.writes.vertices.len() as u32;
                push_quad(
                    self.writes.vertices,
                    width,
                    height,
                    QuadRectU32 {
                        x: 0.0,
                        y: 0.0,
                        width: cw,
                        height: ch,
                        alpha: 1.0,
                    },
                );
                let mut paint_pass = PlannedPass {
                    target: Some(PlannedTarget::Commands),
                    ..PlannedPass::default()
                };
                paint_pass.paints.push(PaintCmd {
                    target_id: out.id,
                    alpha_only: false,
                    color: rgba.map(f32::to_bits),
                    first_vertex,
                });
                self.writes.passes.push(paint_pass);
            }
            self.surfaces.stats_mut().surface_passes += 1;
            return Ok(Some((out, false)));
        }
        let yu_gfx::FrozenSurface::Asset(src_asset) = &layer.source else {
            return Ok(None);
        };
        let tex = if let Some(tex) = self.prepare_deferred_asset(src_asset)? {
            tex
        } else {
            self.source_tex(src_asset)?
        };
        let (w, h) = (tex.width, tex.height);
        if w == 0
            || h == 0
            || layer.src_x.saturating_add(layer.width) > w
            || layer.src_y.saturating_add(layer.height) > h
        {
            return Ok(None);
        }
        if layer.src_x == 0 && layer.src_y == 0 && layer.width == w && layer.height == h {
            return Ok(Some((tex, false)));
        }
        let cropped = self.crop_cached(
            &tex,
            (layer.width, layer.height),
            (layer.src_x, layer.src_y),
            (layer.width, layer.height),
        )?;
        Ok(Some((cropped, false)))
    }
}
