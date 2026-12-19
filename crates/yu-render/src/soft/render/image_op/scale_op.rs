use std::collections::BTreeMap;
use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;

use crate::core::ImageCacheKey;
use crate::soft::ImageOpSig;
use crate::soft::SizeSource;
use crate::soft::render::Snapshots;
use crate::soft::render::TextureRef;
use crate::soft::render::image_op::source::image_source_surface;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::texture::Texture;
use crate::soft::texture::TextureStore;

pub(crate) fn apply_scale_op(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    image: &ImageOp,
    st: &mut RenderState,
    image_cache: &mut BTreeMap<ImageCacheKey, Rc<Texture>>,
    target: &LayerId,
    region: Option<(i64, i64, i64, i64)>,
) -> Result<bool, String> {
    {
        if image.action.is_scale() {
            let (Some(dw), Some(dh)) = (image.sx, image.sy) else {
                return Err("gfx.imageop.size.missing".to_string());
            };

            if dw <= 0.0 || dh <= 0.0 {
                return Ok(true);
            }

            let (dw, dh) = (dw.round() as u32, dh.round() as u32);
            let layer = frame
                .layers
                .iter()
                .find(|layer| layer.id == image.source)
                .ok_or_else(|| "gfx.copy.source.missing".to_string())?;
            let source_key = if st.texture_overrides.contains_key(&image.source) || !image.texts.is_empty() {
                None
            } else {
                match &layer.texture {
                    TextureRef::Asset(key) => Some(SizeSource::Asset(key.clone())),
                    TextureRef::SolidBlack1x1 => Some(SizeSource::Solid),
                    TextureRef::Snapshot(id) => Some(SizeSource::Snapshot(id.0)),
                    TextureRef::Movie { asset, frame } => Some(SizeSource::Movie {
                        asset: asset.clone(),
                        frame: *frame,
                    }),
                    _ => None,
                }
            };
            let key = source_key.as_ref().map(|source| ImageCacheKey {
                source: source.clone(),
                op: ImageOpSig::Size {
                    bilinear: image.action.is_bilinear_scale(),
                    width: dw,
                    height: dh,
                },
                region,
            });
            if let Some(key) = &key {
                if let Some(hit) = image_cache.get(key) {
                    st.texture_overrides.insert(target.clone(), hit.clone());
                    return Ok(true);
                }
            }

            let source = image_source_surface(
                textures,
                snapshots,
                frame,
                st,
                &image.source,
                image.source_texture.as_ref(),
                &image.texts,
                image.texts_signature,
            )?;
            if region.is_none() {
                let texture = crate::soft::texture::Texture {
                    width: source.width,
                    height: source.height,
                    rgba: source.rgba,
                };
                let shared = Rc::new(texture);
                if let Some(key) = key {
                    image_cache.insert(key, shared.clone());
                }
                st.texture_overrides.insert(target.clone(), shared);
                return Ok(true);
            }
            let source = crate::soft::texture::Texture {
                width: source.width,
                height: source.height,
                rgba: source.rgba,
            };
            let scaled = Rc::new(if image.region_from_fixed {
                let hundredths = |value: f64| (value * 100.0).round() as i64;
                crate::core::scale_region_hundredths(
                    &source,
                    dw,
                    dh,
                    [
                        hundredths(image.x.unwrap_or(0.0)),
                        hundredths(image.y.unwrap_or(0.0)),
                        hundredths(image.x2.unwrap_or(0.0)),
                        hundredths(image.y2.unwrap_or(0.0)),
                    ],
                    yu_gfx::ScaleProfile::default(),
                )
            } else {
                crate::core::scale_region(&source, dw, dh, region, image.action.is_bilinear_scale())
            });
            if let Some(key) = key {
                image_cache.insert(key, scaled.clone());
            }
            st.texture_overrides.insert(target.clone(), scaled);
            return Ok(true);
        }
    }
    Ok(false)
}
