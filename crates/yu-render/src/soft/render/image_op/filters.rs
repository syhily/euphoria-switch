use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;
use yu_gfx::error::code;

use crate::soft::apply_horizontal;
use crate::soft::apply_meido;
use crate::soft::apply_rect_paint;
use crate::soft::apply_resize;
use crate::soft::apply_reverse;
use crate::soft::apply_trim;
use crate::soft::apply_vertical;
use crate::soft::render::Snapshots;
use crate::soft::render::TextureRef;
use crate::soft::render::image_op::base_texture::base_texture;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::render::text::compose_source_texts;
use crate::soft::render::text::source_text_base_key;
use crate::soft::texture::TextureStore;

pub(crate) struct FilterTargetRegion<'p> {
    pub target: &'p LayerId,
    pub target_fallback: Option<&'p TextureRef>,
    pub region: Option<(i64, i64, i64, i64)>,
}

pub(crate) fn apply_filters(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    image: &ImageOp,
    st: &mut RenderState,
    params: FilterTargetRegion<'_>,
) -> Result<bool, String> {
    let FilterTargetRegion {
        target,
        target_fallback,
        region,
    } = params;
    {
        let filter_from_source =
            image.target.as_ref().is_some_and(|t| t != &image.source) && image.action.is_in_place_filter();
        let texture = if filter_from_source {
            match st.texture_overrides.get(&image.source) {
                Some(texture) => (**texture).clone(),
                None => base_texture(
                    textures,
                    snapshots,
                    frame,
                    &image.source,
                    image.source_texture.as_ref(),
                    None,
                    image.resize_base,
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
                    image.resize_base,
                )?,
            }
        };
        let mut texture = texture;
        if filter_from_source && !image.texts.is_empty() && !st.text_override_ids.contains(&image.source) {
            let base_key = source_text_base_key(frame, st, &image.source, image.source_texture.as_ref());
            let composed = compose_source_texts(
                textures,
                st,
                &image.source,
                std::rc::Rc::new(texture),
                base_key,
                &image.texts,
                image.texts_signature,
            )?;
            texture = std::rc::Rc::try_unwrap(composed).unwrap_or_else(|rc| (*rc).clone());
        }
        match image.action {
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3 => {
                let Some(set) = image.set.as_ref().and_then(|v| v.as_int()) else {
                    return Err("gfx.imageop.set.missing".to_string());
                };
                apply_rect_paint(&mut texture, image.action.clone(), set, region)?;
            }
            ImageAction::Reverse => {
                if region.is_some() {
                    return Err("gfx.imageop.region.unsupported".to_string());
                }
                apply_reverse(&mut texture);
            }
            ImageAction::Horizontal => {
                if region.is_some() {
                    return Err("gfx.imageop.region.unsupported".to_string());
                }
                apply_horizontal(&mut texture);
            }
            ImageAction::Vertical => {
                if region.is_some() {
                    return Err("gfx.imageop.region.unsupported".to_string());
                }
                apply_vertical(&mut texture);
            }
            ImageAction::Resize => {
                let (x, y, x2, y2) = (
                    image.x.unwrap_or(0.0).round() as i64,
                    image.y.unwrap_or(0.0).round() as i64,
                    image.x2.unwrap_or(0.0).round() as i64,
                    image.y2.unwrap_or(0.0).round() as i64,
                );
                apply_resize(&mut texture, x, y, x2, y2)?;
            }
            ImageAction::Trim => {
                let set = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
                apply_trim(&mut texture, set);
            }
            ImageAction::Other("meido") => {
                let Some(set) = image.set.as_ref().and_then(|v| v.as_int()) else {
                    return Err("gfx.imageop.set.missing".to_string());
                };
                apply_meido(&mut texture, set);
            }
            ImageAction::Rotation => {
                let deg = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
                if filter_from_source {
                    let source = texture;
                    let mut target = base_texture(
                        textures,
                        snapshots,
                        frame,
                        target,
                        target_fallback,
                        image.target_base.as_ref(),
                        image.resize_base,
                    )?;
                    yu_gfx::surface::rotation::apply(&source, &mut target, deg);
                    texture = target;
                } else {
                    texture = yu_gfx::surface::rotation::rotated(&texture, deg);
                }
            }
            ImageAction::Other(
                name @ ("saido" | "akarusa" | "mono" | "mosaic" | "blur" | "diffusion" | "whirlpool" | "raster"
                | "raster2" | "raster3" | "blur2" | "blur3" | "blur4" | "blur5" | "blur6" | "rotation2"),
            ) => {
                let set = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
                let set2 = image.set2.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
                match name {
                    "saido" => crate::soft::imagefilters::apply_saido(&mut texture, set),
                    "akarusa" => crate::soft::imagefilters::apply_akarusa(&mut texture, set),
                    "mono" => crate::soft::imagefilters::apply_mono(&mut texture, set),
                    "mosaic" => crate::soft::imagefilters::apply_mosaic(&mut texture, set),

                    "blur" | "blur4" => {
                        crate::soft::imagefilters::apply_blur(&mut texture, set.max(1), image.alpha_aware);
                    }
                    "blur2" => crate::soft::imagefilters::apply_blur_h(&mut texture, set.max(1), image.alpha_aware),
                    "blur3" => crate::soft::imagefilters::apply_blur_v(&mut texture, set.max(1), image.alpha_aware),
                    "blur5" => crate::soft::imagefilters::apply_blur_alpha_mask(&mut texture, set.max(1)),
                    "blur6" => {
                        if image.alpha_aware {
                            crate::soft::imagefilters::apply_blur_alpha_mask(&mut texture, set.max(1))
                        } else {
                            crate::soft::imagefilters::apply_blur(&mut texture, set.max(1), false)
                        }
                    }
                    "diffusion" => crate::soft::imagefilters::apply_diffusion(&mut texture, set, st.diffusion_seed),
                    "whirlpool" => crate::soft::imagefilters::apply_whirlpool(&mut texture, set),

                    "raster" => crate::soft::imagefilters::apply_raster(
                        &mut texture,
                        set,
                        set2,
                        crate::soft::imagefilters::RasterAxis::Horizontal,
                    ),
                    "raster2" => crate::soft::imagefilters::apply_raster(
                        &mut texture,
                        set,
                        set2,
                        crate::soft::imagefilters::RasterAxis::Vertical,
                    ),
                    "raster3" => crate::soft::imagefilters::apply_raster(
                        &mut texture,
                        set,
                        set2,
                        crate::soft::imagefilters::RasterAxis::Both,
                    ),

                    "rotation2" => crate::soft::imagefilters::apply_rotation(&mut texture, set),
                    _ => return Err(code::IMAGEOP_UNSUPPORTED.to_string()),
                }
            }
            ImageAction::Other("sepia") => crate::soft::imagefilters::apply_sepia(&mut texture),
            _ => return Err(code::IMAGEOP_UNSUPPORTED.to_string()),
        }
        st.texture_overrides.insert(target.clone(), Rc::new(texture));
        Ok(true)
    }
}
