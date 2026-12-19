use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;

use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::FramePlan;
use crate::wgpu::passes::PaintCmd;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::PlannedTarget;
use crate::wgpu::passes::QuadRectU32;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::passes::live_snapshots;
use crate::wgpu::passes::push_quad;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::PlanReads;
use crate::wgpu::plan::copy::crop_texture;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) struct FrozenPrepareCaches<'p> {
    pub gpu: &'p mut TextureCache,
    pub pipelines: &'p mut PipelineCache,
    pub targets: &'p mut TargetSet,
    pub surfaces: &'p mut LayerSurfaces,
}

pub(in crate::wgpu) fn prepare_frozen(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    reads: &PlanReads,
    store: &mut TextureStore,
    params: FrozenPrepareCaches<'_>,
    prepared: &mut Vec<(CopyId, Rc<TexRef>)>,
) -> Result<FramePlan, Diag> {
    let FrozenPrepareCaches {
        gpu,
        pipelines,
        targets,
        surfaces,
    } = params;
    let materialized = targets.materialized_ids();
    let mut live = live_snapshots(frame, &materialized);
    for (&id, surface) in &frame.frozen_pixels {
        if targets.defer_enabled()
            && !reads.snapshots.contains(&id)
            && matches!(surface, yu_gfx::FrozenSurface::Asset(_))
        {
            live.remove(&id);
        } else {
            live.insert(id);
        }
    }
    targets.prune_snapshots(&live, pipelines);
    surfaces.begin_frame(frame.frame);
    let mut plan = FramePlan::default();
    let mut sources = HashMap::new();
    let mut crops = HashMap::new();
    let mut keepalive = BTreeMap::new();
    let mut writes = SurfaceWrites {
        passes: &mut plan.passes,
        vertices: &mut plan.vertices,
        aux: &mut plan.aux_bind_groups,
        transition: &mut plan.transition_bind_groups,
        views: &mut plan.views,
        textures: &mut plan.textures,
        keepalive: &mut keepalive,
    };
    for (&id, surface) in &frame.frozen_pixels {
        if !live.contains(&id) || targets.has_snapshot(id) {
            continue;
        }
        let fill = match surface {
            yu_gfx::FrozenSurface::Asset(asset) => {
                let source = match sources.entry(Rc::as_ptr(asset.pixels())) {
                    std::collections::hash_map::Entry::Occupied(entry) => Rc::clone(entry.get()),
                    std::collections::hash_map::Entry::Vacant(entry) => {
                        Rc::clone(entry.insert(gpu.frozen_asset(ctx, store, asset)?))
                    }
                };
                if asset.is_full() {
                    targets.set_snapshot(id, source);
                    continue;
                }
                let (origin, size) = asset.region();
                let canvas = asset.canvas();
                let key = (source.id, origin, size.width, size.height, canvas.width, canvas.height);
                let tex = if let Some(tex) = crops.get(&key) {
                    surfaces.stats_mut().snapshot_deduped += 1;
                    Rc::clone(tex)
                } else {
                    let tex = crop_texture(
                        ctx,
                        surfaces,
                        &mut writes,
                        &source,
                        (canvas.width, canvas.height),
                        origin,
                        (size.width, size.height),
                    )?;
                    crops.insert(key, Rc::clone(&tex));
                    tex
                };
                prepared.push((id, tex));
                continue;
            }
            yu_gfx::FrozenSurface::Fill(fill) => fill,
        };
        let (width, height) = (fill.canvas.width, fill.canvas.height);
        if fill.covered == fill.canvas && (width, height) == (1, 1) {
            let tex = gpu.ensure_solid_color(ctx, fill.rgba)?;
            targets.set_snapshot(id, gpu.shared(tex).expect("solid color texture"));
            continue;
        }
        let out = surfaces.acquire(ctx, width, height, "frozen fill")?;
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
            pipelines.ensure_paint_pipeline(ctx, false)?;
            pipelines.ensure_paint_bind_group(ctx, false, color)?;
            let first_vertex = writes.vertices.len() as u32;
            push_quad(
                writes.vertices,
                width,
                height,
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
        writes.passes.push(pass);
        writes.views.insert(out.id, out.view.clone());
        surfaces.stats_mut().surface_passes += 1;
        prepared.push((id, out));
    }
    Ok(plan)
}
