use super::*;

pub(crate) fn draw_op(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    op: &Op,
    dst: &mut Surface,
    st: &mut RenderState,
) {
    st.report.ops_total += 1;
    match op {
        Op::Layer(layer) => {
            apply_layer_text(textures, snapshots, frame, layer, st);
            draw_layer(textures, snapshots, frame, op, layer, dst, st)
        }
        Op::Group(group) => {
            if !group.layer.visible {
                st.skip_op(op, "invisible");
                return;
            }
            if let Some(why) = status_reason(op) {
                st.skip_op(op, why);
                return;
            }
            let Some(mode) = supported_blend(group.layer.blend) else {
                st.skip_op(op, format!("blend.{}", group.layer.blend.name()));
                return;
            };
            let Some(surface) = st.offscreens.get(&group.offscreen) else {
                st.skip_op(op, "offscreen.missing");
                return;
            };
            let (width, height) = (surface.width, surface.height);
            if width == 0 || height == 0 {
                st.skip_op(op, "group.size.zero");
                return;
            }
            let (x, y) = (group.layer.transform.x, group.layer.transform.y);
            let filter = frame.filter.mag;
            {
                let image = ImageRef::from_surface(surface);
                let (draw_w, draw_h) = scaled_dims(&group.layer, width, height);
                draw_image(
                    dst,
                    image,
                    x,
                    y,
                    draw_w,
                    draw_h,
                    group.layer.alpha,
                    mode,
                    filter,
                    None,
                    group.layer.alpha_aware,
                );
            }
            st.report.ops_drawn += 1;
        }
        Op::Transition(transition) => {
            draw_transition(textures, snapshots, frame, op, transition, dst, st)
        }
        Op::Mask(_) => {
            let reason = status_reason(op).unwrap_or("mask.unsupported");
            st.skip_op(op, reason);
        }
        Op::Copy(_) => {
            let reason = status_reason(op).unwrap_or("copy.unsupported");
            st.skip_op(op, reason);
        }
        Op::Image(_) => {
            let reason = status_reason(op).unwrap_or("imageop.unsupported");
            st.skip_op(op, reason);
        }
    }
}

pub(crate) fn draw_transition(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    op: &Op,
    transition: &yu_gfx::TransitionDraw,
    dst: &mut Surface,
    st: &mut RenderState,
) {
    let layer = &transition.layer;
    if !layer.visible {
        st.skip_op(op, "invisible");
        return;
    }
    if let Some(why) = status_reason(op) {
        st.skip_op(op, why);
        return;
    }
    let Some(mode) = supported_blend(layer.blend) else {
        st.skip_op(op, format!("blend.{}", layer.blend.name()));
        return;
    };

    let Some(to) = transition.to.as_ref() else {
        draw_layer(textures, snapshots, frame, op, layer, dst, st);
        return;
    };

    let layer_fill = |id: Option<&yu_gfx::LayerId>| {
        id.and_then(|id| frame.layers.iter().find(|l| &l.id == id))
            .and_then(|l| l.fill)
    };
    let from = match resolve_source_with_override(
        textures,
        snapshots,
        st,
        transition.from_layer.as_ref(),
        layer_fill(transition.from_layer.as_ref()),
        &transition.from,
    ) {
        Ok(image) => image,
        Err(reason) => {
            st.skip_op(op, reason);
            return;
        }
    };

    let mask_fill = layer_fill(transition.to_layer.as_ref());
    let mask = match transition.to_base.as_ref() {
        Some(base) => resolve_source_with_override(textures, snapshots, st, None, mask_fill, base),
        None => resolve_source_with_override(
            textures,
            snapshots,
            st,
            transition.to_layer.as_ref(),
            mask_fill,
            to,
        ),
    };
    let mask = match mask {
        Ok(image) => image,
        Err(reason) => {
            st.skip_op(op, reason);
            return;
        }
    };
    let from_ref = from.as_image();
    let mask_ref = mask.as_image();
    let (width, height) = match layer.image_size() {
        Some(size) => (size.width, size.height),
        None => (from_ref.width, from_ref.height),
    };
    let filter = pick_filter(frame, from_ref.width, from_ref.height, width, height);
    let (x, y) = (layer.transform.x, layer.transform.y);

    let (draw_w, draw_h) = scaled_dims(layer, width, height);
    draw_image(
        dst,
        from_ref,
        x,
        y,
        draw_w,
        draw_h,
        layer.alpha,
        mode,
        filter,
        Some(TransitionMask {
            image: mask_ref,
            t: transition.t,
            ta: transition.ta,
            layer_a: layer.alpha,
            transform: transition.mask_transform,
        }),
        layer.alpha_aware,
    );
    st.report.ops_drawn += 1;
}

pub(crate) fn draw_layer(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    op: &Op,
    layer: &Layer,
    dst: &mut Surface,
    st: &mut RenderState,
) {
    if !layer.visible {
        st.skip_op(op, "invisible");
        return;
    }
    if let Some(why) = status_reason(op) {
        st.skip_op(op, why);
        return;
    }
    if !layer.parts.is_empty() {
        st.skip_op(op, "gfx.parts.unsupported");
        return;
    }
    let Some(mode) = supported_blend(layer.blend) else {
        st.skip_op(op, format!("blend.{}", layer.blend.name()));
        return;
    };
    let (scale_x, scale_y) = layer.affine_scale();

    let pixel_alpha = layer.alpha_aware
        || match &layer.texture {
            TextureRef::Asset(key) => textures.has_alpha_channel(key),
            _ => false,
        };

    let override_ok = st
        .override_bases
        .get(&layer.id)
        .is_none_or(|base| base == &layer.texture);
    if let Some(texture) = st.texture_overrides.get(&layer.id).filter(|_| override_ok) {
        let (width, height) = match layer.image_size() {
            Some(size) => (size.width, size.height),
            None => (texture.width, texture.height),
        };
        let filter = pick_filter(frame, texture.width, texture.height, width, height);
        let (x, y) = (layer.transform.x, layer.transform.y);
        {
            let image = ImageRef::from_texture(texture);
            let (draw_w, draw_h) = scaled_dims(layer, width, height);
            draw_image(
                dst,
                image,
                x,
                y,
                draw_w,
                draw_h,
                layer.alpha,
                mode,
                filter,
                None,
                pixel_alpha,
            );
        }
        st.report.ops_drawn += 1;
        return;
    }
    let (explicit_width, explicit_height) = match layer.image_size() {
        Some(size) => (Some(size.width), Some(size.height)),
        None => (None, None),
    };

    match &layer.texture {
        TextureRef::Movie {
            asset,
            frame: movie_frame,
        } => match textures.resolve_movie(asset, *movie_frame) {
            Ok(texture) => {
                let (src_w, src_h) = (texture.width, texture.height);
                let (width, height) = match layer.image_size() {
                    Some(size) => (size.width, size.height),
                    None => (src_w, src_h),
                };
                let filter = pick_filter(frame, src_w, src_h, width, height);
                let (x, y) = (layer.transform.x, layer.transform.y);
                {
                    let image = ImageRef::from_texture(texture);
                    draw_image(
                        dst,
                        image,
                        x,
                        y,
                        f64::from(width) * scale_x,
                        f64::from(height) * scale_y,
                        layer.alpha,
                        mode,
                        filter,
                        None,
                        pixel_alpha,
                    );
                }
                st.report.ops_drawn += 1;
            }
            Err(diag) => st.skip_op(op, diag.code.to_string()),
        },
        TextureRef::Asset(key) => match textures.resolve(key) {
            Ok(texture) => {
                let (natural_width, natural_height) = (texture.width, texture.height);

                let (width, height) = match layer.image_size() {
                    Some(size) => (size.width, size.height),
                    None => (natural_width, natural_height),
                };
                let filter = pick_filter(frame, natural_width, natural_height, width, height);
                let (x, y) = (layer.transform.x, layer.transform.y);
                {
                    let image = ImageRef::from_texture(texture);
                    draw_image(
                        dst,
                        image,
                        x,
                        y,
                        f64::from(width) * scale_x,
                        f64::from(height) * scale_y,
                        layer.alpha,
                        mode,
                        filter,
                        None,
                        pixel_alpha,
                    );
                }
                st.report.ops_drawn += 1;
            }
            Err(diag) => st.skip_op(op, diag.code.to_string()),
        },
        TextureRef::SolidBlack1x1 => {
            let width = explicit_width.unwrap_or(1);
            let height = explicit_height.unwrap_or(1);
            let filter = pick_filter(frame, 1, 1, width, height);
            let (x, y) = (layer.transform.x, layer.transform.y);
            let px = layer.fill.unwrap_or(SOLID_BLACK_PX);
            {
                let image = ImageRef {
                    width: 1,
                    height: 1,
                    rgba: &px,
                };
                draw_image(
                    dst,
                    image,
                    x,
                    y,
                    f64::from(width) * scale_x,
                    f64::from(height) * scale_y,
                    layer.alpha,
                    mode,
                    filter,
                    None,
                    pixel_alpha,
                );
            }
            st.report.ops_drawn += 1;
        }
        TextureRef::Offscreen(id) => {
            let Some(surface) = st.offscreens.get(id) else {
                st.skip_op(op, "offscreen.missing");
                return;
            };
            let (width, height) = (surface.width, surface.height);
            let (x, y) = (layer.transform.x, layer.transform.y);
            {
                let image = ImageRef::from_surface(surface);
                draw_image(
                    dst,
                    image,
                    x,
                    y,
                    f64::from(width) * scale_x,
                    f64::from(height) * scale_y,
                    layer.alpha,
                    mode,
                    frame.filter.mag,
                    None,
                    pixel_alpha,
                );
            }
            st.report.ops_drawn += 1;
        }
        TextureRef::Snapshot(copy_id) => {
            let Some(surface) = snapshots.get(copy_id) else {
                st.skip_op(op, "snapshot.unsupported");
                return;
            };
            let (width, height) = match layer.image_size() {
                Some(size) => (size.width, size.height),
                None => (surface.width, surface.height),
            };
            let filter = pick_filter(frame, surface.width, surface.height, width, height);
            let (x, y) = (layer.transform.x, layer.transform.y);
            {
                let image = ImageRef::from_surface(surface);
                draw_image(
                    dst,
                    image,
                    x,
                    y,
                    f64::from(width) * scale_x,
                    f64::from(height) * scale_y,
                    layer.alpha,
                    mode,
                    filter,
                    None,
                    pixel_alpha,
                );
            }
            st.report.ops_drawn += 1;
        }
        TextureRef::None => st.skip_op(op, "texture.none"),
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_image(
    dst: &mut Surface,
    image: ImageRef<'_>,
    x: f64,
    y: f64,
    dest_width: f64,
    dest_height: f64,
    layer_a: i16,
    blend: BlendMode,
    filter: FilterMode,
    transition: Option<TransitionMask<'_>>,
    pixel_alpha: bool,
) {
    if layer_a == 0 {
        return;
    }

    if transition.as_ref().is_some_and(|mask| mask.t <= 0) {
        return;
    }
    let transition = transition.filter(|mask| mask.t < 256);

    let alpha = if transition.is_some() {
        ((f64::from(layer_a.clamp(0, 256)) * 255.0) / 256.0).round() as u8
    } else {
        layer_alpha(layer_a)
    };
    if dest_width == 0.0
        || dest_height == 0.0
        || image.width == 0
        || image.height == 0
        || dst.width == 0
        || dst.height == 0
    {
        return;
    }

    let flip_x = dest_width < 0.0;
    let flip_y = dest_height < 0.0;
    let (left, top) = if flip_x { (x + dest_width, y) } else { (x, y) };
    let (left, top) = if flip_y {
        (left, top + dest_height)
    } else {
        (left, top)
    };
    let width = dest_width.abs();
    let height = dest_height.abs();

    let clip_x0 = (left.floor() as i64).max(0);
    let clip_y0 = (top.floor() as i64).max(0);
    let clip_x1 = ((left + width).ceil() as i64).min(i64::from(dst.width));
    let clip_y1 = ((top + height).ceil() as i64).min(i64::from(dst.height));
    if clip_x1 <= clip_x0 || clip_y1 <= clip_y0 {
        return;
    }
    let integral =
        left.fract() == 0.0 && top.fract() == 0.0 && width.fract() == 0.0 && height.fract() == 0.0;
    let dest_w_u = width as u32;
    let dest_h_u = height as u32;
    let direct = integral && dest_w_u == image.width && dest_h_u == image.height;
    if direct && transition.is_none() && blend == BlendMode::Normal {
        draw_direct_normal(
            dst,
            image,
            left as i64,
            top as i64,
            flip_x,
            flip_y,
            layer_a,
            pixel_alpha,
            (clip_x0, clip_y0, clip_x1, clip_y1),
        );
        return;
    }

    let shader_stage = transition.is_some();

    let mut mm3 = [0; 4];
    for py in clip_y0..clip_y1 {
        let mut kernel = RowKernel::new(
            blend,
            layer_a,
            pixel_alpha,
            ((py * i64::from(dst.width) + clip_x0) * 4) as usize,
            (clip_x1 - clip_x0) as usize,
        )
        .with_mm3(mm3);
        for px in clip_x0..clip_x1 {
            let dxf = if flip_x {
                x - (px as f64 + 0.5)
            } else {
                (px as f64 + 0.5) - x
            };
            let dyf = if flip_y {
                y - (py as f64 + 0.5)
            } else {
                (py as f64 + 0.5) - y
            };
            let src = if direct {
                let sx = (dxf.max(0.0) as u32).min(image.width - 1);
                let sy = (dyf.max(0.0) as u32).min(image.height - 1);
                image.pixel(sx, sy)
            } else if integral {
                sample(
                    image,
                    dxf.max(0.0) as u32,
                    dyf.max(0.0) as u32,
                    dest_w_u,
                    dest_h_u,
                    filter,
                )
            } else {
                sample_subpixel(image, dxf, dyf, dest_width, dest_height, filter)
            };
            let mut mask_pixel = [0u8; 4];
            let alpha = match transition {
                Some(mask) => {
                    let mask_dxf = if mask.transform.flip_h {
                        dest_width - dxf
                    } else {
                        dxf
                    };
                    let mask_dyf = if mask.transform.flip_v {
                        dest_height - dyf
                    } else {
                        dyf
                    };
                    let mut mask_px = if integral
                        && dest_w_u == mask.image.width
                        && dest_h_u == mask.image.height
                    {
                        let mx = (mask_dxf.max(0.0) as u32).min(mask.image.width - 1);
                        let my = (mask_dyf.max(0.0) as u32).min(mask.image.height - 1);
                        mask.image.pixel(mx, my)
                    } else if integral {
                        sample(
                            mask.image,
                            mask_dxf.max(0.0) as u32,
                            mask_dyf.max(0.0) as u32,
                            dest_w_u,
                            dest_h_u,
                            filter,
                        )
                    } else {
                        sample_subpixel(
                            mask.image,
                            mask_dxf,
                            mask_dyf,
                            dest_width,
                            dest_height,
                            filter,
                        )
                    };
                    if mask.transform.reverse {
                        for c in 0..3 {
                            mask_px[c] = 255 - mask_px[c];
                        }
                    }
                    mask_pixel = mask_px;

                    yu_gfx::mask_transition_alpha(mask_px[2], mask.t, mask.ta, mask.layer_a)
                }
                None => alpha,
            };
            let src_alpha = mul255(src[3], alpha);
            let dst_x = px as u32;
            let dst_y = py as u32;
            let dst_px = dst
                .pixel(dst_x, dst_y)
                .expect("clipped destination is inside surface");
            let out = if let Some(mask) = &transition {
                let per_channel =
                    !pixel_alpha && mask.layer_a >= 256 && mask.ta > 0 && mask.ta < 256;
                let exact = if blend.engine_effective() == BlendMode::Normal {
                    yu_gfx::mask_transition_normal(
                        dst_px,
                        src,
                        mask_pixel,
                        mask.t,
                        mask.ta,
                        mask.layer_a,
                        pixel_alpha,
                    )
                } else {
                    None
                };
                if let Some(out) = exact {
                    out
                } else {
                    let mut out = dst_px;
                    for c in 0..3 {
                        let engine_byte = if per_channel { c } else { 2 };
                        let coverage = mul255(
                            src[3],
                            yu_gfx::mask_transition_alpha(
                                mask_pixel[engine_byte],
                                mask.t,
                                mask.ta,
                                mask.layer_a,
                            ),
                        );
                        out[c] = yu_gfx::surface::composite::blend_channel_shader(
                            dst_px[c], src[c], coverage, blend,
                        );
                    }
                    out
                }
            } else if shader_stage {
                blend_pixel_shader(dst_px, src, src_alpha, blend)
            } else {
                kernel.blend(dst_px, src)
            };
            dst.set_pixel(dst_x, dst_y, out);
        }
        mm3 = kernel.mm3();
    }
}

#[allow(clippy::too_many_arguments)]
pub fn draw_direct_normal(
    dst: &mut Surface,
    image: ImageRef<'_>,
    left: i64,
    top: i64,
    flip_x: bool,
    flip_y: bool,
    layer_a: i16,
    pixel_alpha: bool,
    clip: (i64, i64, i64, i64),
) {
    let (clip_x0, clip_y0, clip_x1, clip_y1) = clip;
    let src_stride = image.width as usize;
    let dst_stride = dst.width as usize;
    let mut mm3 = [0; 4];
    for py in clip_y0..clip_y1 {
        let sy = if flip_y {
            image.height as i64 - 1 - (py - top)
        } else {
            py - top
        };
        let mut kernel = RowKernel::new(
            BlendMode::Normal,
            layer_a,
            pixel_alpha,
            ((py * i64::from(dst.width) + clip_x0) * 4) as usize,
            (clip_x1 - clip_x0) as usize,
        )
        .with_mm3(mm3);
        if flip_x {
            for px in clip_x0..clip_x1 {
                let sx = image.width as i64 - 1 - (px - left);
                let src_index = ((sy as usize * src_stride) + sx as usize) * 4;
                let dst_index = ((py as usize * dst_stride) + px as usize) * 4;
                let src = image.rgba[src_index..src_index + 4].try_into().unwrap();
                let out = kernel.blend(dst.rgba[dst_index..dst_index + 4].try_into().unwrap(), src);
                dst.rgba[dst_index..dst_index + 4].copy_from_slice(&out);
            }
        } else {
            let src_index = ((sy as usize * src_stride) + (clip_x0 - left) as usize) * 4;
            let src = &image.rgba[src_index..src_index + (clip_x1 - clip_x0) as usize * 4];
            let dst_index = ((py as usize * dst_stride) + clip_x0 as usize) * 4;
            kernel.blend_row(&mut dst.rgba[dst_index..dst_index + src.len()], src);
        }
        mm3 = kernel.mm3();
    }
}
