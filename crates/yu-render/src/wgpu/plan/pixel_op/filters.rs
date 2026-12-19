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
pub(crate) fn apply_filters_op(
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
) -> Result<Option<Content>, String> {
    let filter_from_source =
        image.target.as_ref().is_some_and(|t| t != &image.source) && image.action.is_in_place_filter();
    let current = if filter_from_source {
        match contents.get(&image.source).cloned() {
            Some(content) => content,
            None => resolve_target_base(
                ctx,
                frame,
                layers,
                textures,
                gpu,
                targets,
                &image.source,
                bases,
                image.source_texture.as_ref(),
                None,
                image.resize_base,
            )?,
        }
    } else {
        match contents.get(target).cloned() {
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
                image.resize_base,
            )?,
        }
    };

    if image.action.name() == "diffusion" && image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0) / 2 <= 0 {
        return Ok(None);
    }
    let base = materialize(ctx, pipelines, surfaces, writes, &current, "image base")?;
    let mode = match &image.action {
        ImageAction::Reverse => Some(0i32),
        ImageAction::Vertical => Some(2),
        ImageAction::Other("meido") => Some(3),
        ImageAction::Other("saido") => Some(4),
        ImageAction::Other("akarusa") => Some(5),
        ImageAction::Other("mono") => Some(6),
        ImageAction::Other("sepia") => Some(7),
        ImageAction::Other("mosaic") => Some(8),
        ImageAction::Rotation | ImageAction::Other("rotation2") => Some(9),

        ImageAction::Other("raster") => Some(16),
        ImageAction::Other("raster2") => Some(17),
        ImageAction::Other("raster3") => Some(18),
        ImageAction::Other("whirlpool") => Some(19),
        _ => None,
    };

    if image.action.name() == "diffusion" {
        let (width, height) = (base.width, base.height);
        let passes = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0) / 2;
        if passes <= 0 || width < 2 || height < 2 {
            return Ok(None);
        }
        let (x1, y1) = (i64::from(width) - 1, i64::from(height) - 1);
        let rows = (y1 + 1) / 2;
        pipelines
            .ensure_transform_pipeline(ctx)
            .map_err(|d| format!("{}: {}", d.code, d.detail))?;
        let mut current = base.tex.clone();
        for it in 0..passes {
            let nx = (x1 - it + 1) / 2;
            if nx <= 0 {
                break;
            }
            for dir in 0..2u32 {
                let out = surfaces.acquire(ctx, width, height, "diffusion pass")?;
                let base_k = surfaces.diffusion_blocks();
                let bind = pipelines
                    .create_transform_bind_group_n(
                        ctx,
                        &current.view,
                        [20, 0, 0, 0],
                        [0.0; 4],
                        [dir, it as u32, base_k, nx as u32],
                    )
                    .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
                writes.fullscreen(&out, bind, AuxPipeline::Transform);
                surfaces.stats_mut().surface_passes += 1;
                surfaces.advance_diffusion_blocks((rows * nx) as u32);
                current = out;
            }
        }
        let content = finish_content(surfaces, current, width, height, base.display, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(None);
    }

    let blur = matches!(
        &image.action,
        ImageAction::Other("blur" | "blur2" | "blur3" | "blur4" | "blur5" | "blur6")
    );
    if blur {
        let (width, height) = (base.width, base.height);
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let radius = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0).max(1) as i32;
        pipelines
            .ensure_transform_pipeline(ctx)
            .map_err(|d| format!("{}: {}", d.code, d.detail))?;
        let mid = surfaces.acquire(ctx, width, height, "blur horizontal")?;
        let out = surfaces.acquire(ctx, width, height, "blur vertical")?;
        let bind_x = pipelines
            .create_transform_bind_group(ctx, &base.tex.view, [10, radius, 0, 0], [0.0; 4])
            .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
        writes.fullscreen(&mid, bind_x, AuxPipeline::Transform);
        let bind_y = pipelines
            .create_transform_bind_group(ctx, &mid.view, [11, radius, 0, 0], [0.0; 4])
            .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
        writes.fullscreen(&out, bind_y, AuxPipeline::Transform);
        surfaces.stats_mut().surface_passes += 2;
        let content = finish_content(surfaces, out, width, height, base.display, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(None);
    }
    if let Some(mode) = mode {
        let (width, height) = (base.width, base.height);
        if width == 0 || height == 0 {
            return Ok(None);
        }
        let set = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0) as i32;
        let set2 = image.set2.as_ref().and_then(|v| v.as_int()).unwrap_or(0) as i32;
        let out = surfaces.acquire(ctx, width, height, "filter surface")?;
        pipelines
            .ensure_transform_pipeline(ctx)
            .map_err(|d| format!("{}: {}", d.code, d.detail))?;

        let n = if mode == 19 {
            let hyp = (f64::from(width)).powi(2) + (f64::from(height)).powi(2);
            let maxr = ((hyp.sqrt() + 1.0) * 0.5 + 1.0).max(1.0) as u32;
            [maxr, 0, 0, 0]
        } else {
            [0; 4]
        };
        let m = if mode == 9 {
            let deg = f64::from(set).rem_euclid(360.0);
            let (sin, cos) = deg.to_radians().sin_cos();
            let cx = (f64::from(width) - 1.0) / 2.0;
            let cy = (f64::from(height) - 1.0) / 2.0;
            [sin as f32, cos as f32, cx as f32, cy as f32]
        } else {
            [0.0, 0.0, 0.0, 0.0]
        };
        let bind = pipelines
            .create_transform_bind_group_n(ctx, &base.tex.view, [mode, set, set2, 0], m, n)
            .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
        writes.fullscreen(&out, bind, AuxPipeline::Transform);
        surfaces.stats_mut().surface_passes += 1;
        let content = finish_content(surfaces, out, width, height, base.display, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(None);
    }
    Ok(Some(base))
}
