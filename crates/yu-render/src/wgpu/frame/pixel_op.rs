mod composite;
mod filters;
mod geometry;
mod rect_paint;
mod scale;
mod transition;

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::Layer;
use yu_gfx::LayerId;

use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::merge::MergePatches;
use crate::wgpu::frame::passes::SurfaceWrites;
use crate::wgpu::frame::pixel_op::geometry::GeometryOpTarget;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) struct PixelOpEnv<'a, 'w> {
    pub(crate) ctx: &'a GpuContext,
    pub(crate) frame: &'a CompositorFrame,
    pub(crate) layers: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) pipelines: &'a mut PipelineCache,
    pub(crate) targets: &'a mut TargetSet,
    pub(crate) surfaces: &'a mut LayerSurfaces,
    pub(crate) contents: &'a mut Contents,
    pub(crate) bases: &'a mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    pub(crate) writes: &'a mut SurfaceWrites<'w>,
    pub(crate) merge_patches: &'a mut MergePatches,
}

pub(crate) fn apply_image_pixels(
    env: &mut PixelOpEnv<'_, '_>,
    target: &LayerId,
    image: &ImageOp,
    source: Content,
    source2: Option<Content>,
    source3: Option<Content>,
) -> Result<(), Diag> {
    let PixelOpEnv {
        ctx,
        frame,
        layers,
        textures,
        gpu,
        surfaces,
        contents,
        writes,
        ..
    } = env;
    let target_fallback = if target == &image.source {
        image.source_texture.as_ref()
    } else {
        None
    };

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
    } else {
        contents.remove(target);
        contents.clear_base(target);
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
            _ => {
                let fw = f64::from(source.width.saturating_sub(1));
                let fh = f64::from(source.height.saturating_sub(1));
                Some((
                    image.x.unwrap_or(0.0).round().clamp(0.0, fw),
                    image.y.unwrap_or(0.0).round().clamp(0.0, fh),
                    image.x2.unwrap_or(fw).round().clamp(0.0, fw),
                    image.y2.unwrap_or(fh).round().clamp(0.0, fh),
                ))
            }
        }
    } else {
        None
    };
    let int_region =
        region.map(|(x, y, x2, y2)| (x.round() as i64, y.round() as i64, x2.round() as i64, y2.round() as i64));

    if scale::apply_scale_op(scale::ScaleOpParams {
        ctx,
        pipelines: &mut *env.pipelines,
        surfaces,
        contents,
        writes,
        target,
        image,
        source: &source,
    })? {
        return Ok(());
    }
    if transition::apply_transition_ops(
        &mut PixelOpEnv {
            ctx,
            frame,
            layers,
            textures,
            gpu,
            pipelines: &mut *env.pipelines,
            targets: &mut *env.targets,
            surfaces,
            contents,
            bases: &mut *env.bases,
            writes,
            merge_patches: &mut *env.merge_patches,
        },
        target,
        image,
        source.clone(),
        source2,
        source3,
        target_fallback,
    )? {
        return Ok(());
    }
    if composite::apply_composite_op(
        &mut PixelOpEnv {
            ctx,
            frame,
            layers,
            textures,
            gpu,
            pipelines: &mut *env.pipelines,
            targets: &mut *env.targets,
            surfaces,
            contents,
            bases: &mut *env.bases,
            writes,
            merge_patches: &mut *env.merge_patches,
        },
        target,
        image,
        source,
        target_fallback,
    )? {
        return Ok(());
    }
    if rect_paint::apply_rect_paint_ops(
        &mut PixelOpEnv {
            ctx,
            frame,
            layers,
            textures,
            gpu,
            pipelines: &mut *env.pipelines,
            targets: &mut *env.targets,
            surfaces,
            contents,
            bases: &mut *env.bases,
            writes,
            merge_patches: &mut *env.merge_patches,
        },
        target,
        image,
        target_fallback,
        int_region,
    )? {
        return Ok(());
    }
    let Some(base) = filters::apply_filters_op(
        &mut PixelOpEnv {
            ctx,
            frame,
            layers,
            textures,
            gpu,
            pipelines: &mut *env.pipelines,
            targets: &mut *env.targets,
            surfaces,
            contents,
            bases: &mut *env.bases,
            writes,
            merge_patches: &mut *env.merge_patches,
        },
        target,
        image,
        target_fallback,
    )?
    else {
        return Ok(());
    };
    geometry::apply_geometry_ops(
        ctx,
        frame,
        textures,
        gpu,
        surfaces,
        contents,
        GeometryOpTarget {
            writes,
            target,
            image,
            base,
        },
    )
}
