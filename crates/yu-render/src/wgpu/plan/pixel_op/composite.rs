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
use crate::wgpu::passes::AuxPipeline;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::plan::image::finish_content;
use crate::wgpu::plan::image::materialize;
use crate::wgpu::plan::image::merge_patch_rect;
use crate::wgpu::plan::image::push_blit;
use crate::wgpu::plan::image::resolve_target_base;
use crate::wgpu::plan::merge::MergePatches;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_composite_op(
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
    merge_patches: &mut MergePatches,
    target: &LayerId,
    image: &ImageOp,
    source: Content,
    target_fallback: Option<&TextureRef>,
) -> Result<bool, String> {
    {
        if image.action.is_layer_composite() {
            let dx = image.x.map_or(0, |v| v.round() as i32);
            let dy = image.y.map_or(0, |v| v.round() as i32);

            let lower_content = match contents.get(target).cloned() {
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
            let upper_content = materialize(ctx, pipelines, surfaces, writes, &source, "merge upper")?;
            let lower = materialize(ctx, pipelines, surfaces, writes, &lower_content, "merge lower")?;
            let (width, height) = (lower.width, lower.height);
            if width == 0 || height == 0 {
                return Ok(true);
            }

            if image.action == ImageAction::Other("mask_alpha")
                && (lower.tex.width != upper_content.tex.width || lower.tex.height != upper_content.tex.height)
            {
                return Err("gfx.mask.size.mismatch".to_string());
            }

            let src_la = u32::try_from(image.source_alpha.clamp(0, 256)).unwrap_or(256);
            if image.action == ImageAction::Merge && merge_patches.eligible.contains(target) {
                if let Some((origin, extent)) =
                    merge_patch_rect((width, height), (upper_content.width, upper_content.height), (dx, dy))
                {
                    let reuse = merge_patches.private.get(target) == Some(&lower.tex.id);
                    let out = if reuse {
                        lower.tex.clone()
                    } else {
                        surfaces.acquire(ctx, width, height, "merge private surface")?
                    };
                    let patch = match merge_patches.patches.get(&extent) {
                        Some(hit) => hit.clone(),
                        None => {
                            let tex = surfaces.acquire(ctx, extent.0, extent.1, "merge patch")?;
                            merge_patches.patches.insert(extent, tex.clone());
                            tex
                        }
                    };
                    pipelines
                        .ensure_layer_merge_pipeline(ctx)
                        .map_err(|d| d.code.to_string())?;
                    let bind = pipelines
                        .create_layer_merge_bind_group(
                            ctx,
                            &out.view,
                            &upper_content.tex.view,
                            src_la,
                            256,
                            origin,
                            dx,
                            dy,
                        )
                        .map_err(|d| d.code.to_string())?;
                    if !reuse {
                        push_blit(
                            writes,
                            "merge private base",
                            &lower.tex,
                            &out,
                            (0, 0),
                            (0, 0),
                            width,
                            height,
                        )?;
                        surfaces.stats_mut().blits += 1;
                    }
                    writes.fullscreen(&patch, bind, AuxPipeline::LayerMerge);
                    push_blit(writes, "merge patch", &patch, &out, (0, 0), origin, extent.0, extent.1)?;
                    let stats = surfaces.stats_mut();
                    stats.surface_passes += 1;
                    stats.blits += 1;
                    stats.merge_patch_draws += 1;
                    stats.merge_pixels += u64::from(extent.0) * u64::from(extent.1);
                    merge_patches.private.insert(target.clone(), out.id);
                    let content = finish_content(surfaces, out, width, height, lower.display, None);
                    surfaces.set_content(target, content.clone());
                    contents.insert(target.clone(), content);
                    return Ok(true);
                }
            }
            let out = surfaces.acquire(ctx, width, height, "merge surface")?;

            let dst_la = u32::try_from(image.target_alpha.clamp(0, 256)).unwrap_or(256);

            let (bind, pipeline) = if image.action == ImageAction::Merge {
                pipelines
                    .ensure_layer_merge_pipeline(ctx)
                    .map_err(|d| d.code.to_string())?;
                (
                    pipelines
                        .create_layer_merge_bind_group(
                            ctx,
                            &lower.tex.view,
                            &upper_content.tex.view,
                            src_la,
                            256,
                            (0, 0),
                            dx,
                            dy,
                        )
                        .map_err(|diag| diag.code.to_string())?,
                    AuxPipeline::LayerMerge,
                )
            } else {
                let mode = match image.action {
                    ImageAction::Merge2 => 0,
                    ImageAction::Other("xor") => 1,

                    ImageAction::Other("mask_alpha") => 3,
                    _ => 2,
                };
                pipelines
                    .ensure_composite_pipeline(ctx)
                    .map_err(|d| d.code.to_string())?;
                let bg = pipelines
                    .create_composite_bind_group(
                        ctx,
                        &lower.tex.view,
                        &upper_content.tex.view,
                        mode,
                        src_la,
                        dst_la,
                        dx,
                        dy,
                    )
                    .map_err(|diag| diag.code.to_string())?;
                (bg, AuxPipeline::Composite)
            };
            writes.fullscreen(&out, bind, pipeline);
            let stats = surfaces.stats_mut();
            stats.surface_passes += 1;
            if image.action == ImageAction::Merge {
                stats.merge_pixels += u64::from(width) * u64::from(height);
            }
            let content = finish_content(surfaces, out, width, height, lower.display, None);
            surfaces.set_content(target, content.clone());
            contents.insert(target.clone(), content);
            return Ok(true);
        }
    }
    Ok(false)
}
