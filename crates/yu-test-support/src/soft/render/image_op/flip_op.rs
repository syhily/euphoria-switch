use std::rc::Rc;

use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;
use yu_render::core::ImageCacheKey;
use yu_render::core::ImageSource;

use crate::soft::ImageOpSig;
use crate::soft::imageop::apply_horizontal;
use crate::soft::imageop::apply_reverse;
use crate::soft::imageop::apply_vertical;
use crate::soft::render::TextureRef;
use crate::soft::render::image_op::base_texture::base_texture;
use crate::soft::render::image_op::scale_op::SoftImageOpContext;

pub(crate) fn apply_flip_op(
    ctx: &mut SoftImageOpContext<'_, '_>,
    image: &ImageOp,
    target: &LayerId,
    target_fallback: Option<&TextureRef>,
) -> Result<bool, String> {
    let textures = &mut *ctx.textures;
    let snapshots = ctx.snapshots;
    let frame = ctx.frame;
    let st = &mut *ctx.st;
    let image_cache = &mut *ctx.image_cache;
    {
        if matches!(
            image.action,
            ImageAction::Reverse | ImageAction::Horizontal | ImageAction::Vertical
        ) {
            if let Some(src) = st.texture_overrides.get(&image.source) {
                let mut texture = (**src).clone();
                match image.action {
                    ImageAction::Reverse => apply_reverse(&mut texture),
                    ImageAction::Vertical => apply_vertical(&mut texture),
                    _ => apply_horizontal(&mut texture),
                }
                st.texture_overrides.insert(target.clone(), Rc::new(texture));
                return Ok(true);
            }
            if let Some(layer) = frame.layers.iter().find(|l| l.id == image.source) {
                let sig = match image.action {
                    ImageAction::Reverse => ImageOpSig::Reverse,
                    ImageAction::Vertical => ImageOpSig::Vertical,
                    _ => ImageOpSig::Horizontal,
                };
                let source_id = match &layer.texture {
                    TextureRef::Asset(key) => Some(ImageSource::Asset(key.clone())),
                    TextureRef::SolidBlack1x1 => Some(ImageSource::Solid),
                    TextureRef::Snapshot(id) => Some(ImageSource::Snapshot(id.0)),
                    TextureRef::Movie { asset, frame } => Some(ImageSource::Movie {
                        asset: asset.clone(),
                        frame: *frame,
                    }),
                    _ => None,
                };
                let key = source_id.map(|source| ImageCacheKey {
                    source,
                    op: sig,
                    region: None,
                });
                if let Some(key) = &key
                    && let Some(hit) = image_cache.get(key)
                {
                    st.texture_overrides.insert(target.clone(), hit.clone());
                    return Ok(true);
                }
                let mut texture = base_texture(
                    textures,
                    snapshots,
                    frame,
                    target,
                    target_fallback,
                    image.target_base.as_ref(),
                    None,
                )?;
                match image.action {
                    ImageAction::Reverse => apply_reverse(&mut texture),
                    ImageAction::Vertical => apply_vertical(&mut texture),
                    _ => apply_horizontal(&mut texture),
                }
                let shared = Rc::new(texture);
                if let Some(key) = key {
                    image_cache.insert(key, shared.clone());
                }
                st.texture_overrides.insert(target.clone(), shared);
                return Ok(true);
            }
        }
    }
    Ok(false)
}
