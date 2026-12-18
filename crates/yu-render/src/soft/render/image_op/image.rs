use super::*;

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

    let command_base = image
        .target_base
        .as_ref()
        .map(|base| base.texture.clone())
        .or_else(|| {
            if target == &image.source {
                image.source_texture.clone()
            } else {
                None
            }
        });
    if let Some(base) = command_base {
        if st
            .override_bases
            .get(target)
            .is_some_and(|prev| prev != &base)
        {
            st.texture_overrides.remove(target);
        }
        st.override_bases.insert(target.clone(), base);
    } else {
        st.override_bases.remove(target);
    }

    if image.action.is_layer_composite() {
        let dx = image.x.map_or(0, |v| v.round() as i64);
        let dy = image.y.map_or(0, |v| v.round() as i64);

        let upper = image_source_surface(
            textures,
            snapshots,
            frame,
            st,
            &image.source,
            image.source_texture.as_ref(),
            &image.texts,
            image.texts_signature,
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
        let upper = crate::soft::texture::Texture {
            width: upper.width,
            height: upper.height,
            rgba: upper.rgba,
        };

        let src_layer_alpha = u32::from(image.source_alpha.clamp(0, 256) as u16);
        let dst_layer_alpha = u32::from(image.target_alpha.clamp(0, 256) as u16);
        match &image.action {
            ImageAction::Merge => crate::soft::imagefilters::apply_merge_at_layers(
                &mut lower,
                &upper,
                false,
                dx,
                dy,
                src_layer_alpha,
                256,
            ),
            ImageAction::Merge2 => crate::soft::imagefilters::apply_merge_at_layers(
                &mut lower,
                &upper,
                true,
                dx,
                dy,
                src_layer_alpha,
                dst_layer_alpha,
            ),
            ImageAction::Other("xor") => {
                crate::soft::imagefilters::apply_bitwise_at(&mut lower, &upper, true, dx, dy)
            }
            ImageAction::Other("and") => {
                crate::soft::imagefilters::apply_bitwise_at(&mut lower, &upper, false, dx, dy)
            }

            ImageAction::Other("mask_alpha") => {
                if lower.width != upper.width || lower.height != upper.height {
                    return Err("gfx.mask.size.mismatch".to_string());
                }
                for i in 0..(lower.width as usize * lower.height as usize) {
                    lower.rgba[i * 4 + 3] = upper.rgba[i * 4 + 2];
                }
            }
            _ => return Err("gfx.imageop.unsupported".to_string()),
        }
        st.texture_overrides.insert(target.clone(), Rc::new(lower));
        return Ok(());
    }

    let region = if matches!(
        &image.action,
        ImageAction::Other("transition" | "transition2")
    ) {
        None
    } else {
        match (image.x, image.y, image.x2, image.y2) {
            (Some(x), Some(y), Some(x2), Some(y2)) => Some((
                x.round() as i64,
                y.round() as i64,
                x2.round() as i64,
                y2.round() as i64,
            )),
            (None, None, None, None) => None,
            _ => return Err("gfx.imageop.region.partial".to_string()),
        }
    };
    if image.action.is_scale() {
        let (Some(dw), Some(dh)) = (image.sx, image.sy) else {
            return Err("gfx.imageop.size.missing".to_string());
        };

        if dw <= 0.0 || dh <= 0.0 {
            return Ok(());
        }

        let (dw, dh) = (dw.round() as u32, dh.round() as u32);
        let layer = frame
            .layers
            .iter()
            .find(|layer| layer.id == image.source)
            .ok_or_else(|| "gfx.copy.source.missing".to_string())?;
        let source_key =
            if st.texture_overrides.contains_key(&image.source) || !image.texts.is_empty() {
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
                return Ok(());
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
            return Ok(());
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
        return Ok(());
    }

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
            st.texture_overrides
                .insert(target.clone(), Rc::new(texture));
            return Ok(());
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
                    return Ok(());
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
            return Ok(());
        }
    }

    if matches!(&image.action, ImageAction::Other("transition"))
        && image.x.is_none()
        && image.y.is_none()
    {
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
            from_id,
            image.source_texture.as_ref(),
            &image.texts,
            image.texts_signature,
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
        st.texture_overrides
            .insert(target.clone(), Rc::new(blended));
        return Ok(());
    }
    if matches!(
        &image.action,
        ImageAction::Other("transition" | "transition2")
    ) {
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
            from_id,
            image.source_texture.as_ref(),
            &image.texts,
            image.texts_signature,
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

        let target_is_source =
            target == from_id || target == to_id || mask_id.is_some_and(|id| target == id);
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
            crate::soft::imageop::transition2_into(base, &from, &to, &mask, dx, dy, set, set2)
        } else {
            let blend = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
            crate::soft::imageop::transition_into(base, &from, &to, dx, dy, blend)
        };
        st.texture_overrides.insert(target.clone(), Rc::new(out));
        return Ok(());
    }

    let filter_from_source = image.target.as_ref().is_some_and(|t| t != &image.source)
        && image.action.is_in_place_filter();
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
    if filter_from_source
        && !image.texts.is_empty()
        && !st.text_override_ids.contains(&image.source)
    {
        let base_key =
            source_text_base_key(frame, st, &image.source, image.source_texture.as_ref());
        let composed = compose_source_texts(
            textures,
            st,
            &image.source,
            texture,
            base_key,
            &image.texts,
            image.texts_signature,
        )?;
        texture = (*composed).clone();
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
                texture = yu_gfx::surface::rotation::apply_new(&texture, deg);
            }
        }
        ImageAction::Other(
            name @ ("saido" | "akarusa" | "mono" | "mosaic" | "blur" | "diffusion" | "whirlpool"
            | "raster" | "raster2" | "raster3" | "blur2" | "blur3" | "blur4" | "blur5"
            | "blur6" | "rotation2"),
        ) => {
            let set = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
            let set2 = image.set2.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
            match name {
                "saido" => crate::soft::imagefilters::apply_saido(&mut texture, set),
                "akarusa" => crate::soft::imagefilters::apply_akarusa(&mut texture, set),
                "mono" => crate::soft::imagefilters::apply_mono(&mut texture, set),
                "mosaic" => crate::soft::imagefilters::apply_mosaic(&mut texture, set),

                "blur" | "blur4" => {
                    crate::soft::imagefilters::apply_blur(
                        &mut texture,
                        set.max(1),
                        image.alpha_aware,
                    );
                }
                "blur2" => crate::soft::imagefilters::apply_blur_h(
                    &mut texture,
                    set.max(1),
                    image.alpha_aware,
                ),
                "blur3" => crate::soft::imagefilters::apply_blur_v(
                    &mut texture,
                    set.max(1),
                    image.alpha_aware,
                ),
                "blur5" => {
                    crate::soft::imagefilters::apply_blur_alpha_mask(&mut texture, set.max(1))
                }
                "blur6" => {
                    if image.alpha_aware {
                        crate::soft::imagefilters::apply_blur_alpha_mask(&mut texture, set.max(1))
                    } else {
                        crate::soft::imagefilters::apply_blur(&mut texture, set.max(1), false)
                    }
                }
                "diffusion" => {
                    crate::soft::imagefilters::apply_diffusion(&mut texture, set, st.diffusion_seed)
                }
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
                _ => return Err("gfx.imageop.unsupported".to_string()),
            }
        }
        ImageAction::Other("sepia") => crate::soft::imagefilters::apply_sepia(&mut texture),
        _ => return Err("gfx.imageop.unsupported".to_string()),
    }
    st.texture_overrides
        .insert(target.clone(), Rc::new(texture));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn image_source_surface(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    st: &mut RenderState,
    id: &LayerId,
    fallback: Option<&TextureRef>,
    texts: &[yu_gfx::TextDraw],
    texts_signature: u64,
) -> Result<Surface, String> {
    let surface = layer_surface(textures, snapshots, frame, id, st, fallback)?;
    if texts.is_empty() {
        return Ok(surface);
    }
    let base_key = source_text_base_key(frame, st, id, fallback);
    let base = Texture {
        width: surface.width,
        height: surface.height,
        rgba: surface.rgba,
    };
    let composed = compose_source_texts(textures, st, id, base, base_key, texts, texts_signature)?;
    Ok(Surface::from_texture(composed.as_ref()))
}
