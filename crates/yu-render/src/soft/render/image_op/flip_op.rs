use std::collections::BTreeMap;
use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;

use crate::core::ImageCacheKey;
use crate::core::ImageSource;
use crate::soft::ImageOpSig;
use crate::soft::imageop::apply_horizontal;
use crate::soft::imageop::apply_reverse;
use crate::soft::imageop::apply_vertical;
use crate::soft::render::Snapshots;
use crate::soft::render::TextureRef;
use crate::soft::render::image_op::base_texture::base_texture;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::texture::Texture;
use crate::soft::texture::TextureStore;

pub(crate) fn apply_flip_op(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    image: &ImageOp,
    st: &mut RenderState,
    image_cache: &mut BTreeMap<ImageCacheKey, Rc<Texture>>,
    target: &LayerId,
    target_fallback: Option<&TextureRef>,
) -> Result<bool, String> {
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
                if let Some(key) = &key {
                    if let Some(hit) = image_cache.get(key) {
                        st.texture_overrides.insert(target.clone(), hit.clone());
                        return Ok(true);
                    }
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
