mod composite;
mod filters;
mod flip;
mod geometry;
mod rect_paint;
mod scale;
mod transition;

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
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::plan::merge::MergePatches;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_image_pixels(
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
    source2: Option<Content>,
    source3: Option<Content>,
    force_bilinear_scale: bool,
) -> Result<(), String> {
    let target_fallback = if target == &image.source {
        image.source_texture.as_ref()
    } else {
        None
    };

    let live_texture = layers.get(target).map(|layer| &layer.texture);

    let replayed_snapshot = target_fallback.filter(|t| matches!(t, TextureRef::Snapshot(_)));
    if let Some(base) = replayed_snapshot.or(live_texture) {
        if !contents.base_matches(target, Some(base)) {
            contents.remove(target);
        }
        contents.set_base(target, base.clone());
    } else {
        let command_base = image.target_base.as_ref().map(|base| base.texture.clone()).or_else(|| {
            if target == &image.source {
                image.source_texture.clone()
            } else {
                None
            }
        });
        if let Some(base) = command_base {
            if !contents.base_matches(target, Some(&base)) {
                contents.remove(target);
            }
            contents.set_base(target, base);
        }
    }
    let uses_region = image.action.is_scale()
        || image.action.is_resize()
        || matches!(
            image.action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        );
    let region = if uses_region {
        match (image.x, image.y, image.x2, image.y2) {
            (Some(x), Some(y), Some(x2), Some(y2)) => {
                if image.region_from_fixed {
                    Some((x.round(), y.round(), x2.round(), y2.round()))
                } else {
                    Some((x, y, x2, y2))
                }
            }
            (None, None, None, None) => None,
            _ => return Err("gfx.imageop.region.partial".to_string()),
        }
    } else {
        None
    };
    let int_region =
        region.map(|(x, y, x2, y2)| (x.round() as i64, y.round() as i64, x2.round() as i64, y2.round() as i64));

    if scale::apply_scale_op(
        ctx,
        frame,
        textures,
        gpu,
        surfaces,
        contents,
        target,
        image,
        source.clone(),
        force_bilinear_scale,
        region,
    )? {
        return Ok(());
    }
    if flip::apply_flip_op(surfaces, contents, target, image, source.clone())? {
        return Ok(());
    }
    if transition::apply_transition_ops(
        ctx,
        frame,
        layers,
        textures,
        gpu,
        pipelines,
        targets,
        surfaces,
        contents,
        bases,
        writes,
        target,
        image,
        source.clone(),
        source2.clone(),
        source3.clone(),
        target_fallback,
    )? {
        return Ok(());
    }
    if composite::apply_composite_op(
        ctx,
        frame,
        layers,
        textures,
        gpu,
        pipelines,
        targets,
        surfaces,
        contents,
        bases,
        writes,
        merge_patches,
        target,
        image,
        source.clone(),
        target_fallback,
    )? {
        return Ok(());
    }
    if rect_paint::apply_rect_paint_ops(
        ctx,
        frame,
        layers,
        textures,
        gpu,
        pipelines,
        targets,
        surfaces,
        contents,
        bases,
        writes,
        target,
        image,
        target_fallback,
        int_region,
    )? {
        return Ok(());
    }
    let Some(base) = filters::apply_filters_op(
        ctx,
        frame,
        layers,
        textures,
        gpu,
        pipelines,
        targets,
        surfaces,
        contents,
        bases,
        writes,
        target,
        image,
        target_fallback,
    )?
    else {
        return Ok(());
    };
    geometry::apply_geometry_ops(
        ctx, frame, textures, gpu, surfaces, contents, writes, target, image, base,
    )
}
