use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;

use crate::soft::imageop::Transition2Params;
use crate::soft::render::Snapshots;
use crate::soft::render::TextureRef;
use crate::soft::render::image_op::base_texture::base_texture;
use crate::soft::render::image_op::source::SourceSurfaceQuery;
use crate::soft::render::image_op::source::image_source_surface;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::render::text::layer_surface;
use crate::soft::texture::TextureStore;

pub(crate) fn apply_transition_op(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    image: &ImageOp,
    st: &mut RenderState,
    target: &LayerId,
    target_fallback: Option<&TextureRef>,
) -> Result<bool, String> {
    {
        if matches!(&image.action, ImageAction::Other("transition")) && image.x.is_none() && image.y.is_none() {
            let from_id = &image.source;
            let to_id = image
                .source2
                .as_ref()
                .ok_or_else(|| "gfx.imageop.source.missing".to_string())?;
            let from = image_source_surface(
                textures,
                snapshots,
                frame,
                st,
                SourceSurfaceQuery {
                    id: from_id,
                    fallback: image.source_texture.as_ref(),
                    texts: &image.texts,
                    texts_signature: image.texts_signature,
                },
            )?;
            let to = layer_surface(textures, snapshots, frame, to_id, st, None)?;
            let blend = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);

            let size = match st.texture_overrides.get(target) {
                Some(texture) => Some((texture.width, texture.height)),
                None => base_texture(
                    textures,
                    snapshots,
                    frame,
                    target,
                    target_fallback,
                    image.target_base.as_ref(),
                    None,
                )
                .ok()
                .map(|base| (base.width, base.height)),
            };
            let blended = crate::soft::imageop::blend_transition(
                &crate::soft::texture::Texture {
                    width: from.width,
                    height: from.height,
                    rgba: from.rgba,
                },
                &crate::soft::texture::Texture {
                    width: to.width,
                    height: to.height,
                    rgba: to.rgba,
                },
                blend,
                size,
            );
            st.texture_overrides.insert(target.clone(), Rc::new(blended));
            return Ok(true);
        }
        if matches!(&image.action, ImageAction::Other("transition" | "transition2")) {
            let from_id = &image.source;
            let to_id = image
                .source2
                .as_ref()
                .ok_or_else(|| "gfx.imageop.source.missing".to_string())?;
            let is_t2 = matches!(&image.action, ImageAction::Other("transition2"));
            let mask_id = if is_t2 {
                Some(
                    image
                        .source3
                        .as_ref()
                        .ok_or_else(|| "gfx.imageop.source.missing".to_string())?,
                )
            } else {
                None
            };
            let from = image_source_surface(
                textures,
                snapshots,
                frame,
                st,
                SourceSurfaceQuery {
                    id: from_id,
                    fallback: image.source_texture.as_ref(),
                    texts: &image.texts,
                    texts_signature: image.texts_signature,
                },
            )?;
            let to = layer_surface(textures, snapshots, frame, to_id, st, None)?;
            let from = crate::soft::texture::Texture {
                width: from.width,
                height: from.height,
                rgba: from.rgba,
            };
            let to = crate::soft::texture::Texture {
                width: to.width,
                height: to.height,
                rgba: to.rgba,
            };

            let target_is_source = target == from_id || target == to_id || mask_id.is_some_and(|id| target == id);
            let base = if target_is_source {
                match st.texture_overrides.get(target) {
                    Some(texture) => (**texture).clone(),
                    None => base_texture(
                        textures,
                        snapshots,
                        frame,
                        target,
                        target_fallback,
                        image.target_base.as_ref(),
                        None,
                    )?,
                }
            } else {
                match st.texture_overrides.remove(target) {
                    Some(texture) => Rc::try_unwrap(texture).unwrap_or_else(|rc| (*rc).clone()),
                    None => base_texture(
                        textures,
                        snapshots,
                        frame,
                        target,
                        target_fallback,
                        image.target_base.as_ref(),
                        None,
                    )?,
                }
            };
            let dx = image.x.map_or(0, |v| v.round() as i64);
            let dy = image.y.map_or(0, |v| v.round() as i64);
            let out = if let Some(mask_id) = mask_id {
                let mask = layer_surface(textures, snapshots, frame, mask_id, st, None)?;
                let mask = crate::soft::texture::Texture {
                    width: mask.width,
                    height: mask.height,
                    rgba: mask.rgba,
                };
                let set = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
                let set2 = image.set2.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
                crate::soft::imageop::transition2_into(base, &from, &to, &mask, Transition2Params { dx, dy, set, set2 })
            } else {
                let blend = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
                crate::soft::imageop::transition_into(base, &from, &to, dx, dy, blend)
            };
            st.texture_overrides.insert(target.clone(), Rc::new(out));
            return Ok(true);
        }
    }
    Ok(false)
}
