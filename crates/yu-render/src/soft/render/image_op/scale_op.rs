use std::collections::BTreeMap;
use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;

use crate::core::ImageCacheKey;
use crate::soft::ImageOpSig;
use crate::soft::SizeSource;
use crate::soft::render::SharedSourceImage;
use crate::soft::render::Snapshots;
use crate::soft::render::TextureRef;
use crate::soft::render::image_op::source::SourceSurfaceQuery;
use crate::soft::render::image_op::source::image_source_shared;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::texture::Texture;
use crate::soft::texture::TextureStore;

pub(crate) struct SoftImageOpContext<'p, 's> {
    pub textures: &'p mut TextureStore,
    pub snapshots: &'p Snapshots,
    pub frame: &'p CompositorFrame,
    pub st: &'p mut RenderState<'s>,
    pub image_cache: &'p mut BTreeMap<ImageCacheKey, Rc<Texture>>,
}

pub(crate) fn apply_scale_op(
    ctx: &mut SoftImageOpContext<'_, '_>,
    image: &ImageOp,
    target: &LayerId,
    region: Option<(i64, i64, i64, i64)>,
) -> Result<bool, String> {
    let textures = &mut *ctx.textures;
    let snapshots = ctx.snapshots;
    let frame = ctx.frame;
    let st = &mut *ctx.st;
    let image_cache = &mut *ctx.image_cache;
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
            if let Some(key) = &key
                && let Some(hit) = image_cache.get(key)
            {
                st.texture_overrides.insert(target.clone(), hit.clone());
                return Ok(true);
            }

            let source = image_source_shared(
                &mut *textures,
                snapshots,
                frame,
                &mut *st,
                SourceSurfaceQuery {
                    id: &image.source,
                    fallback: image.source_texture.as_ref(),
                    texts: &image.texts,
                    texts_signature: image.texts_signature,
                },
            )?;
            if region.is_none() {
                let shared = match source {
                    SharedSourceImage::Texture(rc) => rc,
                    SharedSourceImage::Surface(arc) => Rc::new(Texture {
                        width: arc.width,
                        height: arc.height,
                        rgba: arc.rgba.clone(),
                    }),
                };
                if let Some(key) = key {
                    image_cache.insert(key, Rc::clone(&shared));
                }
                st.texture_overrides.insert(target.clone(), shared);
                return Ok(true);
            }
            let img = source.image();
            let owned;
            let src_tex: &Texture = match &source {
                SharedSourceImage::Texture(rc) => rc,
                SharedSourceImage::Surface(_) => {
                    owned = Texture {
                        width: img.width,
                        height: img.height,
                        rgba: img.rgba.to_vec(),
                    };
                    &owned
                }
            };
            let scaled = Rc::new(if image.region_from_fixed {
                let hundredths = |value: f64| (value * 100.0).round() as i64;
                crate::core::scale_region_hundredths(
                    src_tex,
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
                crate::core::scale_region(src_tex, dw, dh, region, image.action.is_bilinear_scale())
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
