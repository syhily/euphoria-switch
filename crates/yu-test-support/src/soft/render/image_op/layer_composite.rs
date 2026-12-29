use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;
use yu_gfx::error::code;

use crate::soft::render::SharedSourceImage;
use crate::soft::render::Snapshots;
use crate::soft::render::TextureRef;
use crate::soft::render::image_op::base_texture::base_texture;
use crate::soft::render::image_op::source::SourceSurfaceQuery;
use crate::soft::render::image_op::source::image_source_shared;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::texture::TextureStore;

pub(crate) fn apply_layer_composite(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    image: &ImageOp,
    st: &mut RenderState,
    target: &LayerId,
    target_fallback: Option<&TextureRef>,
) -> Result<bool, String> {
    {
        if image.action.is_layer_composite() {
            let dx = image.x.map_or(0, |v| v.round() as i64);
            let dy = image.y.map_or(0, |v| v.round() as i64);

            let upper = image_source_shared(
                textures,
                snapshots,
                frame,
                st,
                SourceSurfaceQuery {
                    id: &image.source,
                    fallback: image.source_texture.as_ref(),
                    texts: &image.texts,
                    texts_signature: image.texts_signature,
                },
            )?;
            let mut lower = match st.texture_overrides.remove(target) {
                Some(t) => Rc::try_unwrap(t).unwrap_or_else(|rc| (*rc).clone()),
                None => base_texture(
                    textures,
                    snapshots,
                    frame,
                    target,
                    target_fallback,
                    image.target_base.as_ref(),
                    None,
                )?,
            };

            match &upper {
                SharedSourceImage::Texture(rc) => {
                    blend_into_lower(&mut lower, rc.as_ref(), image, dx, dy)?;
                }
                SharedSourceImage::Surface(arc) => {
                    blend_into_lower(&mut lower, arc.as_ref(), image, dx, dy)?;
                }
            }
            st.texture_overrides.insert(target.clone(), Rc::new(lower));
            return Ok(true);
        }
    }
    Ok(false)
}

fn blend_into_lower(
    lower: &mut crate::soft::texture::Texture,
    upper: &impl yu_gfx::surface::RgbaView,
    image: &ImageOp,
    dx: i64,
    dy: i64,
) -> Result<(), String> {
    let src_layer_alpha = u32::from(image.source_alpha.clamp(0, 256) as u16);
    let dst_layer_alpha = u32::from(image.target_alpha.clamp(0, 256) as u16);
    match &image.action {
        ImageAction::Merge => {
            crate::soft::imagefilters::apply_merge_at_layers(lower, upper, false, dx, dy, src_layer_alpha, 256)
        }
        ImageAction::Merge2 => crate::soft::imagefilters::apply_merge_at_layers(
            lower,
            upper,
            true,
            dx,
            dy,
            src_layer_alpha,
            dst_layer_alpha,
        ),
        ImageAction::Other("xor") => crate::soft::imagefilters::apply_bitwise_at(lower, upper, true, dx, dy),
        ImageAction::Other("and") => crate::soft::imagefilters::apply_bitwise_at(lower, upper, false, dx, dy),
        ImageAction::Other("mask_alpha") => {
            let (uw, uh, urgba) = (upper.rgba_width(), upper.rgba_height(), upper.rgba_bytes());
            if lower.width != uw || lower.height != uh {
                return Err("gfx.mask.size.mismatch".to_string());
            }
            for (lpx, upx) in lower.rgba.chunks_exact_mut(4).zip(urgba.chunks_exact(4)) {
                lpx[3] = upx[2];
            }
        }
        _ => return Err(code::IMAGEOP_UNSUPPORTED.to_string()),
    }
    Ok(())
}
