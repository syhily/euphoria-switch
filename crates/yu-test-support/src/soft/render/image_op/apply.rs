use std::collections::BTreeMap;
use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;
use yu_render::core::ImageCacheKey;

use crate::soft::render::Snapshots;
use crate::soft::render::image_op::filters::FilterTargetRegion;
use crate::soft::render::image_op::filters::apply_filters;
use crate::soft::render::image_op::flip_op::apply_flip_op;
use crate::soft::render::image_op::layer_composite::apply_layer_composite;
use crate::soft::render::image_op::scale_op::SoftImageOpContext;
use crate::soft::render::image_op::scale_op::apply_scale_op;
use crate::soft::render::image_op::transition_op::apply_transition_op;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::texture::Texture;
use crate::soft::texture::TextureStore;

pub(crate) fn apply_image_op(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    pass_target: &LayerId,
    image: &ImageOp,
    st: &mut RenderState,
    image_cache: &mut BTreeMap<ImageCacheKey, Rc<Texture>>,
) -> Result<(), String> {
    let target = image.target.as_ref().unwrap_or(&image.source);
    if target != pass_target {
        return Err("gfx.imageop.target.mismatch".to_string());
    }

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
        if st.override_bases.get(target).is_some_and(|prev| prev != &base) {
            st.texture_overrides.remove(target);
        }
        st.override_bases.insert(target.clone(), base);
    } else {
        st.override_bases.remove(target);
    }

    if apply_layer_composite(textures, snapshots, frame, image, st, target, target_fallback)? {
        return Ok(());
    }

    let region = if matches!(&image.action, ImageAction::Other("transition" | "transition2")) {
        None
    } else {
        match (image.x, image.y, image.x2, image.y2) {
            (Some(x), Some(y), Some(x2), Some(y2)) => {
                Some((x.round() as i64, y.round() as i64, x2.round() as i64, y2.round() as i64))
            }
            (None, None, None, None) => None,
            _ => return Err("gfx.imageop.region.partial".to_string()),
        }
    };

    if apply_scale_op(
        &mut SoftImageOpContext {
            textures: &mut *textures,
            snapshots,
            frame,
            st: &mut *st,
            image_cache: &mut *image_cache,
        },
        image,
        target,
        region,
    )? {
        return Ok(());
    }
    if apply_flip_op(
        &mut SoftImageOpContext {
            textures,
            snapshots,
            frame,
            st,
            image_cache,
        },
        image,
        target,
        target_fallback,
    )? {
        return Ok(());
    }
    if apply_transition_op(textures, snapshots, frame, image, st, target, target_fallback)? {
        return Ok(());
    }
    apply_filters(
        &mut *textures,
        snapshots,
        frame,
        image,
        &mut *st,
        FilterTargetRegion {
            target,
            target_fallback,
            region,
        },
    )?;
    Ok(())
}
