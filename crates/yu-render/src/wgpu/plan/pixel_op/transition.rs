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
use crate::wgpu::plan::image::resolve_target_base;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_transition_ops(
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
    source: Content,
    source2: Option<Content>,
    source3: Option<Content>,
    target_fallback: Option<&TextureRef>,
) -> Result<bool, String> {
    {
        let is_t2 = matches!(&image.action, ImageAction::Other("transition2"));
        let anchored = is_t2
            || (matches!(&image.action, ImageAction::Other("transition")) && (image.x.is_some() || image.y.is_some()));
        if anchored {
            let Some(to) = source2.as_ref() else {
                return Err("gfx.imageop.source.missing".to_string());
            };

            let base_content = match contents.get(target).cloned() {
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
            let base = materialize(ctx, pipelines, surfaces, writes, &base_content, "transition base")?;
            if base.width == 0 || base.height == 0 {
                return Ok(true);
            }
            let from = materialize(ctx, pipelines, surfaces, writes, &source, "transition from")?;
            let to_m = materialize(ctx, pipelines, surfaces, writes, to, "transition to")?;
            let mask = if is_t2 {
                let Some(mask) = source3.as_ref() else {
                    return Err("gfx.imageop.source.missing".to_string());
                };
                materialize(ctx, pipelines, surfaces, writes, mask, "transition mask")?
            } else {
                to_m.clone()
            };
            let dx = image.x.map_or(0, |v| v.round() as i32);
            let dy = image.y.map_or(0, |v| v.round() as i32);
            let set = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0).clamp(0, 256) as i32;
            let set2 = image.set2.as_ref().and_then(|v| v.as_int()).unwrap_or(0).clamp(0, 256) as i32;
            let out = surfaces.acquire(ctx, base.width, base.height, "transition anchored surface")?;
            pipelines
                .ensure_anchor_transition_pipeline(ctx)
                .map_err(|d| d.code.to_string())?;
            let bind = pipelines
                .create_anchor_transition_bind_group(
                    ctx,
                    &base.tex.view,
                    &from.tex.view,
                    &to_m.tex.view,
                    &mask.tex.view,
                    u32::from(is_t2),
                    dx,
                    dy,
                    set,
                    set2,
                )
                .map_err(|diag| diag.code.to_string())?;
            writes.fullscreen(&out, bind, AuxPipeline::Transition);
            surfaces.stats_mut().surface_passes += 1;
            let content = finish_content(surfaces, out, base.width, base.height, base_content.display, None);
            surfaces.set_content(target, content.clone());
            contents.insert(target.clone(), content);
            return Ok(true);
        }

        if matches!(&image.action, ImageAction::Other("transition")) {
            let Some(to) = source2 else {
                return Err("gfx.imageop.source.missing".to_string());
            };
            let blend = image.set.as_ref().and_then(|value| value.as_int()).unwrap_or(0);

            let target_base = match contents.get(target).cloned() {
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
            let f = (blend.clamp(0, 255) as u32) + 1;
            if target_base.width == 0 || target_base.height == 0 || to.width == 0 || to.height == 0 {
                return Ok(true);
            }

            let target_size = (target_base.width, target_base.height);
            if to.is_identity() && target_size == (to.width, to.height) && (f >= 256 || source.tex.id == to.tex.id) {
                let content = finish_content(surfaces, to.tex.clone(), to.width, to.height, target_base.display, None);
                surfaces.set_content(target, content.clone());
                contents.insert(target.clone(), content);
                surfaces.stats_mut().transitions_elided += 1;
                return Ok(true);
            }
            let out = surfaces.acquire(ctx, target_size.0, target_size.1, "transition surface")?;

            pipelines.ensure_lerp_pipeline(ctx).map_err(|d| d.code.to_string())?;
            let bind = pipelines
                .create_lerp_bind_group(ctx, &source.tex.view, &to.tex.view, f, target_size.0)
                .map_err(|diag| diag.code.to_string())?;
            writes.fullscreen(&out, bind, AuxPipeline::Lerp);
            surfaces.stats_mut().surface_passes += 1;
            let content = finish_content(surfaces, out, target_size.0, target_size.1, target_base.display, None);
            surfaces.set_content(target, content.clone());
            contents.insert(target.clone(), content);
            return Ok(true);
        }
    }
    Ok(false)
}
