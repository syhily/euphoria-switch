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
            let upper_owned;
            let upper_tex: &crate::soft::texture::Texture = match &upper {
                SharedSourceImage::Texture(rc) => rc,
                SharedSourceImage::Surface(arc) => {
                    upper_owned = crate::soft::texture::Texture {
                        width: arc.width,
                        height: arc.height,
                        rgba: arc.rgba.clone(),
                    };
                    &upper_owned
                }
            };

            let src_layer_alpha = u32::from(image.source_alpha.clamp(0, 256) as u16);
            let dst_layer_alpha = u32::from(image.target_alpha.clamp(0, 256) as u16);
            match &image.action {
                ImageAction::Merge => crate::soft::imagefilters::apply_merge_at_layers(
                    &mut lower,
                    upper_tex,
                    false,
                    dx,
                    dy,
                    src_layer_alpha,
                    256,
                ),
                ImageAction::Merge2 => crate::soft::imagefilters::apply_merge_at_layers(
                    &mut lower,
                    upper_tex,
                    true,
                    dx,
                    dy,
                    src_layer_alpha,
                    dst_layer_alpha,
                ),
                ImageAction::Other("xor") => {
                    crate::soft::imagefilters::apply_bitwise_at(&mut lower, upper_tex, true, dx, dy)
                }
                ImageAction::Other("and") => {
                    crate::soft::imagefilters::apply_bitwise_at(&mut lower, upper_tex, false, dx, dy)
                }

                ImageAction::Other("mask_alpha") => {
                    if lower.width != upper_tex.width || lower.height != upper_tex.height {
                        return Err("gfx.mask.size.mismatch".to_string());
                    }
                    for i in 0..(lower.width as usize * lower.height as usize) {
                        lower.rgba[i * 4 + 3] = upper_tex.rgba[i * 4 + 2];
                    }
                }
                _ => return Err(code::IMAGEOP_UNSUPPORTED.to_string()),
            }
            st.texture_overrides.insert(target.clone(), Rc::new(lower));
            return Ok(true);
        }
    }
    Ok(false)
}
