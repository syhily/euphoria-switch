use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::core::TextureStore;
use crate::wgpu::LayerSurfaces;
use crate::wgpu::PipelineCache;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::PaintCmd;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::PlannedTarget;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::passes::push_quad;
use crate::wgpu::plan::image::finish_content;
use crate::wgpu::plan::image::materialize;
use crate::wgpu::plan::image::push_blit;
use crate::wgpu::plan::image::resolve_target_base;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_rect_paint_ops(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    layers: &HashMap<&LayerId, &Layer>,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    targets: &mut TargetSet,
    surfaces: &mut LayerSurfaces,
    contents: &mut Contents,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    writes: &mut SurfaceWrites<'_>,
    target: &LayerId,
    image: &ImageOp,
    target_fallback: Option<&TextureRef>,
    int_region: Option<(i64, i64, i64, i64)>,
) -> Result<bool, String> {
    {
        if matches!(
            image.action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        ) {
            let Some(set) = image.set.as_ref().and_then(|value| value.as_int()) else {
                return Err("gfx.imageop.set.missing".to_string());
            };
            let current = match contents.get(target).cloned() {
                Some(content) => content,
                None => resolve_target_base(
                    ctx,
                    frame,
                    layers,
                    textures,
                    gpu,
                    targets,
                    target,
                    bases,
                    target_fallback,
                    image.target_base.as_ref(),
                    None,
                )?,
            };
            let alpha_only = matches!(image.action, ImageAction::RectPaint2);
            let replaces = int_region.is_none() && !alpha_only;
            let display = current.display;

            let base = if replaces {
                None
            } else {
                Some(materialize(ctx, pipelines, surfaces, writes, &current, "paint base")?)
            };
            let (width, height) = base
                .as_ref()
                .map(|base| (base.width, base.height))
                .unwrap_or((current.width, current.height));
            let out = surfaces.acquire(ctx, width, height, "paint surface")?;
            writes.remember(&out);
            if !replaces {
                let base = base.as_ref().expect("a partial-layer replace must have a base surface");
                let mut pass = PlannedPass {
                    target: Some(PlannedTarget::Commands),
                    ..PlannedPass::default()
                };
                pass.clear_targets.push(out.id);
                writes.passes.push(pass);
                push_blit(writes, "paint", &base.tex, &out, (0, 0), (0, 0), width, height)?;
            }
            let (x0, y0, x1, y1) = match int_region {
                Some(region) => region,
                None => (0, 0, i64::from(width) - 1, i64::from(height) - 1),
            };
            let x0 = x0.max(0) as u32;
            let y0 = y0.max(0) as u32;
            let x1 = x1.min(i64::from(width) - 1);
            let y1 = y1.min(i64::from(height) - 1);
            if x1 >= i64::from(x0) && y1 >= i64::from(y0) {
                let (x1, y1) = (x1 as u32, y1 as u32);
                let set = set as u32;
                let color: [f32; 4] = match image.action {
                    ImageAction::RectPaint => [
                        ((set >> 16) & 0xff) as f32 / 255.0,
                        ((set >> 8) & 0xff) as f32 / 255.0,
                        (set & 0xff) as f32 / 255.0,
                        1.0,
                    ],
                    ImageAction::RectPaint2 => [0.0, 0.0, 0.0, (set & 0xff) as f32 / 255.0],
                    _ => [
                        ((set >> 16) & 0xff) as f32 / 255.0,
                        ((set >> 8) & 0xff) as f32 / 255.0,
                        (set & 0xff) as f32 / 255.0,
                        ((set >> 24) & 0xff) as f32 / 255.0,
                    ],
                };
                if replaces {
                    let mut pass = PlannedPass {
                        target: Some(PlannedTarget::Commands),
                        ..PlannedPass::default()
                    };
                    pass.clear_colors.push((out.id, color));
                    writes.passes.push(pass);
                    surfaces.stats_mut().surface_passes += 1;
                } else {
                    pipelines
                        .ensure_paint_pipeline(ctx, alpha_only)
                        .map_err(|d| d.code.to_string())?;
                    pipelines
                        .ensure_paint_bind_group(ctx, alpha_only, color)
                        .map_err(|diag| diag.code.to_string())?;
                    let first_vertex = writes.vertices.len() as u32;
                    push_quad(
                        writes.vertices,
                        width,
                        height,
                        f64::from(x0),
                        f64::from(y0),
                        x1 - x0 + 1,
                        y1 - y0 + 1,
                        1.0,
                    );
                    let mut pass = PlannedPass {
                        target: Some(PlannedTarget::Commands),
                        first_vertex,
                        ..PlannedPass::default()
                    };
                    pass.paints.push(PaintCmd {
                        target_id: out.id,
                        alpha_only,
                        color: color.map(f32::to_bits),
                        first_vertex,
                    });
                    writes.passes.push(pass);
                    surfaces.stats_mut().surface_passes += 1;
                }
            } else {
                surfaces.stats_mut().surface_passes += 0;
            }
            let content = finish_content(surfaces, out, width, height, display, None);
            surfaces.set_content(target, content.clone());
            contents.insert(target.clone(), content);
            return Ok(true);
        }
    }
    Ok(false)
}
