use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::BlendMode;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;

use crate::wgpu::device::GpuContext;
use crate::wgpu::exact_compose::ExactBatchItem;
use crate::wgpu::exact_compose::ExactGpuParams;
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

type SubCropKey = (u64, u32, u32, u32, u32);

pub(in crate::wgpu) fn prepare_frozen(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    reads: &PlanReads,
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
    let mut preparing = BTreeSet::new();
    {
        let mut writes = SurfaceWrites {
            passes: &mut plan.passes,
            vertices: &mut plan.vertices,
            aux: &mut plan.aux_bind_groups,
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
                    if let Some(source) = prepare_asset_gpu(
                        ctx,
                        asset,
                        gpu,
                        pipelines,
                        surfaces,
                        &mut sources,
                        &mut writes,
                        &mut preparing,
                        &mut crops,
                    )? {
                        if asset.is_full() {
                            prepared.push((id, source));
                            continue;
                        }
                        let (origin, size) = asset.region();
                        let canvas = asset.canvas();
                        let key = (source.id, origin.0, origin.1, size.width, size.height);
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
                    let source = match sources.entry(asset.storage_identity()) {
                        std::collections::hash_map::Entry::Occupied(entry) => Rc::clone(entry.get()),
                        std::collections::hash_map::Entry::Vacant(entry) => {
                            Rc::clone(entry.insert(gpu.frozen_asset(ctx, asset)?))
                        }
                    };
                    if asset.is_full() {
                        targets.set_snapshot(id, source);
                        continue;
                    }
                    let (origin, size) = asset.region();
                    let canvas = asset.canvas();
                    let key = (source.id, origin.0, origin.1, size.width, size.height);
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
            let out = surfaces.acquire(ctx, width.max(1), height.max(1), "frozen fill")?;
            writes.remember(&out);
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
            writes.passes.push(pass);
            surfaces.stats_mut().surface_passes += 1;
            prepared.push((id, out));
        }
    }
    Ok(plan)
}

#[allow(clippy::too_many_arguments)]
fn prepare_asset_gpu(
    ctx: &GpuContext,
    asset: &yu_gfx::FrozenAsset,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    surfaces: &mut LayerSurfaces,
    sources: &mut HashMap<usize, Rc<TexRef>>,
    writes: &mut SurfaceWrites<'_>,
    preparing: &mut BTreeSet<usize>,
    crops: &mut HashMap<SubCropKey, Rc<TexRef>>,
) -> Result<Option<Rc<TexRef>>, Diag> {
    if let Some(cached) = gpu.cached_frozen(asset) {
        return Ok(Some(cached));
    }
    let Some(spec) = asset.unmaterialized_composite_plan() else {
        return Ok(None);
    };
    let key = asset.storage_identity();
    if !preparing.insert(key) {
        return Ok(None);
    }
    let result = build_gpu_composite(ctx, &spec, gpu, pipelines, surfaces, sources, writes, preparing, crops);
    preparing.remove(&key);
    if let Ok(Some(tex)) = &result {
        gpu.insert_frozen_gpu(asset, tex);
    }
    result
}

#[allow(clippy::too_many_arguments)]
fn layer_source_tex(
    ctx: &GpuContext,
    layer: &yu_gfx::surface::composite::GpuCompositeLayer,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    surfaces: &mut LayerSurfaces,
    sources: &mut HashMap<usize, Rc<TexRef>>,
    writes: &mut SurfaceWrites<'_>,
    preparing: &mut BTreeSet<usize>,
    crops: &mut HashMap<SubCropKey, Rc<TexRef>>,
) -> Result<Option<(Rc<TexRef>, bool)>, Diag> {
    if let Some(rgba) = layer.solid {
        let id = gpu.ensure_solid_color(ctx, rgba)?;
        let Some(tex) = gpu.shared(id) else {
            return Ok(None);
        };
        writes.remember(&tex);
        return Ok(Some((tex, true)));
    }
    if let Some(fc) = &layer.fill_canvas {
        let (width, height) = (layer.width, layer.height);
        let out = surfaces.acquire(ctx, width.max(1), height.max(1), "frozen canvas fill")?;
        writes.remember(&out);
        let padding = fc.padding.map(|v| f32::from(v) / 255.0);
        let rgba = fc.rgba.map(|v| f32::from(v) / 255.0);
        let mut clear_pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };
        clear_pass.clear_colors.push((out.id, padding));
        writes.passes.push(clear_pass);
        let cw = fc.covered.width.min(width);
        let ch = fc.covered.height.min(height);
        if cw > 0 && ch > 0 {
            pipelines.ensure_paint_pipeline(ctx, false)?;
            pipelines.ensure_paint_bind_group(ctx, false, rgba)?;
            let first_vertex = writes.vertices.len() as u32;
            push_quad(
                writes.vertices,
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
            writes.passes.push(paint_pass);
        }
        surfaces.stats_mut().surface_passes += 1;
        return Ok(Some((out, false)));
    }
    let yu_gfx::FrozenSurface::Asset(src_asset) = &layer.source else {
        return Ok(None);
    };
    let tex = if let Some(tex) = prepare_asset_gpu(
        ctx, src_asset, gpu, pipelines, surfaces, sources, writes, preparing, crops,
    )? {
        tex
    } else {
        match sources.entry(src_asset.storage_identity()) {
            std::collections::hash_map::Entry::Occupied(entry) => Rc::clone(entry.get()),
            std::collections::hash_map::Entry::Vacant(entry) => {
                Rc::clone(entry.insert(gpu.frozen_asset(ctx, src_asset)?))
            }
        }
    };
    let (w, h) = (tex.width, tex.height);
    if w == 0 || h == 0 || layer.src_x.saturating_add(layer.width) > w || layer.src_y.saturating_add(layer.height) > h {
        return Ok(None);
    }
    if layer.src_x == 0 && layer.src_y == 0 && layer.width == w && layer.height == h {
        return Ok(Some((tex, false)));
    }
    let key = (tex.id, layer.src_x, layer.src_y, layer.width, layer.height);
    if let Some(cached) = crops.get(&key) {
        surfaces.stats_mut().snapshot_deduped += 1;
        return Ok(Some((Rc::clone(cached), false)));
    }
    let cropped = crop_texture(
        ctx,
        surfaces,
        writes,
        &tex,
        (layer.width, layer.height),
        (layer.src_x, layer.src_y),
        (layer.width, layer.height),
    )?;
    crops.insert(key, Rc::clone(&cropped));
    Ok(Some((cropped, false)))
}

fn paint_axis(start: i64, end: i64, limit: u32) -> (u32, u32) {
    if limit == 0 {
        return (0, 0);
    }
    let last = i64::from(limit - 1);
    let left = start.clamp(0, last);
    let right = end.clamp(0, last).saturating_add(1);
    (left as u32, (right - left).max(0) as u32)
}

#[allow(clippy::too_many_arguments)]
fn build_gpu_composite(
    ctx: &GpuContext,
    spec: &yu_gfx::surface::composite::GpuCompositePlan,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    surfaces: &mut LayerSurfaces,
    sources: &mut HashMap<usize, Rc<TexRef>>,
    writes: &mut SurfaceWrites<'_>,
    preparing: &mut BTreeSet<usize>,
    crops: &mut HashMap<SubCropKey, Rc<TexRef>>,
) -> Result<Option<Rc<TexRef>>, Diag> {
    let width = spec.size.width;
    let height = spec.size.height;
    if width == 0 || height == 0 {
        return Ok(None);
    }
    for layer in &spec.layers {
        if layer.width == 0 || layer.height == 0 {
            continue;
        }
        if BlendMode::from_code(i64::from(layer.mode_code)).is_none() {
            return Ok(None);
        }
    }

    let out = surfaces.acquire(ctx, width, height, "frozen gpu composite")?;
    writes.remember(&out);

    let mut items: Vec<ExactBatchItem> = Vec::with_capacity(spec.layers.len());
    for layer in &spec.layers {
        if layer.width == 0 || layer.height == 0 {
            continue;
        }
        let Some((src_tex_ref, unit_solid)) =
            layer_source_tex(ctx, layer, gpu, pipelines, surfaces, sources, writes, preparing, crops)?
        else {
            return Ok(None);
        };
        let left = layer.dst_x.min(width);
        let top = layer.dst_y.min(height);
        let right = layer.dst_x.saturating_add(layer.width).min(width);
        let bottom = layer.dst_y.saturating_add(layer.height).min(height);
        if right <= left || bottom <= top {
            continue;
        }
        let (src_w, src_h) = if unit_solid {
            (1, 1)
        } else {
            let (sw, sh) = (src_tex_ref.width, src_tex_ref.height);
            if sw != layer.width || sh != layer.height {
                return Ok(None);
            }
            (sw, sh)
        };
        items.push(ExactBatchItem {
            params: ExactGpuParams {
                dst_w: width,
                dst_h: height,
                src_tex_w: src_w,
                src_tex_h: src_h,
                mask_tex_w: 0,
                mask_tex_h: 0,
                clip_x0: left as i32,
                clip_y0: top as i32,
                clip_w: right - left,
                clip_h: bottom - top,
                layer_a: i32::from(layer.layer_a),
                mode_code: u32::from(layer.mode_code),
                flags: if layer.pixel_alpha { 513 } else { 512 },
                t: 0,
                ta: 0,
                pad0: 0,
                left: layer.dst_x as f32,
                top: layer.dst_y as f32,
                dest_w: layer.width as f32,
                dest_h: layer.height as f32,
                uv0: 0.0,
                uv1: 0.0,
                uv2: 1.0,
                uv3: 1.0,
            },
            src_key: src_tex_ref.id,
            src_view: src_tex_ref.view.clone(),
            mask_key: 0,
            mask_view: None,
        });
    }

    if items.is_empty() {
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };
        pass.clear_colors.push((
            out.id,
            [
                f32::from(spec.clear[0]) / 255.0,
                f32::from(spec.clear[1]) / 255.0,
                f32::from(spec.clear[2]) / 255.0,
                f32::from(spec.clear[3]) / 255.0,
            ],
        ));
        writes.passes.push(pass);
        surfaces.stats_mut().surface_passes += 1;
    } else {
        writes.passes.push(PlannedPass {
            target: Some(PlannedTarget::Surface(out.id)),
            clear: wgpu::Color {
                r: f64::from(spec.clear[0]) / 255.0,
                g: f64::from(spec.clear[1]) / 255.0,
                b: f64::from(spec.clear[2]) / 255.0,
                a: f64::from(spec.clear[3]) / 255.0,
            },
            load: false,
            batch_exact: items,
            ..PlannedPass::default()
        });
        surfaces.stats_mut().surface_passes += 1;
    }

    for &(alpha_only, rgba, region) in &spec.paints {
        let (x, y, x2, y2) = region.unwrap_or_else(|| (0, 0, i64::from(width) - 1, i64::from(height) - 1));
        let (left, w) = paint_axis(x, x2, width);
        let (top, h) = paint_axis(y, y2, height);
        if w == 0 || h == 0 {
            continue;
        }
        pipelines.ensure_paint_pipeline(ctx, alpha_only)?;
        let color_f = rgba.map(|v| f32::from(v) / 255.0);
        pipelines.ensure_paint_bind_group(ctx, alpha_only, color_f)?;
        let first_vertex = writes.vertices.len() as u32;
        push_quad(
            writes.vertices,
            width,
            height,
            QuadRectU32 {
                x: f64::from(left),
                y: f64::from(top),
                width: w,
                height: h,
                alpha: 1.0,
            },
        );
        let mut paint_pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };
        paint_pass.paints.push(PaintCmd {
            target_id: out.id,
            alpha_only,
            color: color_f.map(f32::to_bits),
            first_vertex,
        });
        writes.passes.push(paint_pass);
        surfaces.stats_mut().surface_passes += 1;
    }

    Ok(Some(out))
}
