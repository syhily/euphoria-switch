use super::*;

impl GfxState {
    #[allow(clippy::too_many_arguments)]
    pub fn cgact_image(
        &mut self,
        name: &str,
        action: ImageAction,
        source: &LayerId,
        target: Option<LayerId>,
        set: Option<EngineValue>,
        set2: Option<EngineValue>,
        set_str: Option<Vec<u8>>,
        sx: Option<f64>,
        sy: Option<f64>,
        mut x: Option<f64>,
        mut y: Option<f64>,
        mut x2: Option<f64>,
        mut y2: Option<f64>,
        region_from_fixed: bool,
    ) {
        if !self.nodes.contains_key(source) {
            if !self.nodes.contains_key(source) {
                self.push_diag(
                    "CGACT",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!("image-op source `{}` does not exist", source.display()),
                    ),
                );
                return;
            }
        }

        let explicit_target = target.is_some();
        let target = target.or_else(|| Some(source.clone()));
        if let Some(t) = &target {
            if !self.nodes.contains_key(t) {
                let size = matches!(
                    action,
                    ImageAction::RectPaint2
                        | ImageAction::Reverse
                        | ImageAction::Horizontal
                        | ImageAction::Vertical
                )
                .then(|| self.layer_surface_size(source))
                .flatten();
                if !self.create_cgact_target(t, TextureRef::SolidBlack1x1, size) {
                    return;
                }
            }
            if self.nodes.get(t).is_some_and(|n| n.layer.is_group()) {
                self.push_diag(
                    "CGACT",
                    error::unimplemented(
                        error::code::IMAGEOP_UNSUPPORTED,
                        "image-op target is a layer group: write-to-composite-texture semantics are not evidenced",
                    ),
                );
                return;
            }
        }

        if action.is_meido()
            && !explicit_target
            && [sx, sy, x, y, x2, y2].iter().all(Option::is_none)
            && set2.is_none()
            && set_str.is_none()
            && !self.glyph_chains.contains_key(source)
            && self
                .layer(source)
                .is_some_and(|layer| match &layer.texture {
                    TextureRef::Asset(_) => true,
                    TextureRef::Snapshot(id) => {
                        self.frozen_surface(*id)
                            .is_some_and(|surface| match surface {
                                crate::FrozenSurface::Fill(_) => true,
                                crate::FrozenSurface::Asset(_) => surface.source_file().is_some(),
                            })
                    }
                    _ => false,
                })
        {
            if let Some(gain) = set.as_ref().and_then(EngineValue::as_int) {
                if self.update_surface(source, None, SurfaceEdit::Meido(gain)) {
                    self.next_texture_seq();
                    return;
                }
            }
        }

        if self.lower_glyph_chain(
            &action,
            source,
            target.as_ref(),
            explicit_target,
            set.as_ref(),
            sx,
            sy,
            x,
            y,
        ) {
            return;
        }

        let region_whole = region_covers_whole(
            self.nodes.get(source).and_then(|n| n.layer.image_size()),
            x,
            y,
            x2,
            y2,
        );
        let explicit_target = target.is_some();
        let target = target.or_else(|| Some(source.clone()));
        if action == ImageAction::Rotation
            && [sx, sy, x, y, x2, y2].iter().all(Option::is_none)
            && set2.is_none()
            && set_str.is_none()
            && !self.glyph_chains.contains_key(source)
        {
            if let Some(degrees) = set.as_ref().and_then(EngineValue::as_int) {
                let reuse = target.as_ref() != Some(source);
                if self.update_surface(
                    target.as_ref().unwrap(),
                    None,
                    SurfaceEdit::Rotation(source, degrees, reuse),
                ) {
                    if let Some(node) = self.nodes.get_mut(target.as_ref().unwrap()) {
                        Arc::make_mut(&mut node.layer).alpha_aware = degrees % 180 != 0;
                    }
                    self.next_texture_seq();
                    return;
                }
            }
        }
        let target_base = target
            .as_ref()
            .and_then(|target| self.image_target_base(target));
        let status = if matches!(
            action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        ) {
            if explicit_target && target.as_ref() != Some(source) {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else {
                match rect_paint_precheck(self.nodes.get(source), &set, &set2, &set_str, sx, sy) {
                    Ok(()) => OpStatus::Executable,
                    Err(reason) => OpStatus::Unimplemented(reason),
                }
            }
        } else if let Some(transform) = crate::surface::PixelTransform::from_action(&action) {
            if explicit_target && target.as_ref() != Some(source) {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else if x.is_some() || y.is_some() || x2.is_some() || y2.is_some() {
                OpStatus::Unimplemented("gfx.imageop.region.unsupported")
            } else {
                match self
                    .nodes
                    .get(source)
                    .map(|n| (&n.layer.texture, n.layer.texture_status))
                {
                    Some((
                        texture @ (TextureRef::Snapshot(_)
                        | TextureRef::Asset(_)
                        | TextureRef::SolidBlack1x1),
                        LayerStatus::Executable,
                    )) => {
                        let snapshot = matches!(texture, TextureRef::Snapshot(_));
                        if self.update_surface(source, None, SurfaceEdit::Transform(transform)) {
                            self.next_texture_seq();
                            return;
                        }
                        if snapshot {
                            OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported")
                        } else {
                            OpStatus::Executable
                        }
                    }
                    Some((TextureRef::Movie { .. }, LayerStatus::Executable)) => {
                        OpStatus::Executable
                    }
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                }
            }
        } else if action.is_scale() {
            match (sx, sy) {
                (Some(w), Some(h)) if w > 0.0 && h > 0.0 => match self.nodes.get(source) {
                    Some(n)
                        if matches!(
                            n.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) && n.layer.texture_status == LayerStatus::Executable =>
                    {
                        OpStatus::Executable
                    }
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                },
                _ => OpStatus::Unimplemented("gfx.imageop.size.missing"),
            }
        } else if action.is_layer_composite() {
            let upper = self.nodes.get(source);
            match (upper, target.as_ref().and_then(|t| self.nodes.get(t))) {
                (Some(upper), Some(lower))
                    if lower.layer.texture_status == LayerStatus::Executable
                        && upper.layer.texture_status == LayerStatus::Executable
                        && matches!(
                            lower.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        )
                        && matches!(
                            upper.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) =>
                {
                    OpStatus::Executable
                }
                _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
            }
        } else if action.is_in_place_filter() {
            let trim_mask = if action.is_trim() {
                set.as_ref().and_then(EngineValue::as_int)
            } else {
                None
            };
            if explicit_target && target.as_ref() != Some(source) && !action.is_in_place_filter() {
                OpStatus::Unimplemented("gfx.imageop.id2.unsupported")
            } else if action.is_trim() && set.is_some() && trim_mask.is_none() {
                OpStatus::Unimplemented("gfx.imageop.set.type")
            } else if action.is_trim() && trim_mask.is_some_and(|v| !(0..=15).contains(&v)) {
                OpStatus::Unimplemented("gfx.imageop.set.range")
            } else if (x.is_some() || y.is_some() || x2.is_some() || y2.is_some())
                && !action.is_resize()
            {
                OpStatus::Unimplemented("gfx.imageop.region.unsupported")
            } else {
                match self.nodes.get(source) {
                    Some(n)
                        if matches!(
                            n.layer.texture,
                            TextureRef::Asset(_)
                                | TextureRef::Snapshot(_)
                                | TextureRef::SolidBlack1x1
                                | TextureRef::Movie { .. }
                        ) && n.layer.texture_status == LayerStatus::Executable =>
                    {
                        OpStatus::Executable
                    }
                    _ => OpStatus::Unimplemented("gfx.imageop.copy_source.unsupported"),
                }
            }
        } else {
            OpStatus::Unimplemented("gfx.imageop.unsupported")
        };
        let executable = status == OpStatus::Executable;
        let color_only = action.is_color_filter();

        let keeps_text_on_composite = matches!(
            &action,
            ImageAction::Merge
                | ImageAction::Merge2
                | ImageAction::Other("xor")
                | ImageAction::Other("and")
                | ImageAction::Other("mask_alpha")
        );
        let seq = self.next_texture_seq();
        let image_action = action.clone();
        let flag_effect = paint_flag(&image_action, set.as_ref(), region_whole);

        let source_texture = self
            .nodes
            .get(source)
            .map(|n| n.layer.texture.clone())
            .filter(|t| !matches!(t, TextureRef::None));

        let alpha_aware = self.nodes.get(source).is_some_and(|n| n.layer.alpha_aware);

        let source_layer_alpha = self.nodes.get(source).map(|n| n.layer.alpha).unwrap_or(256);

        let target_layer_alpha = target
            .as_ref()
            .or(Some(source))
            .and_then(|id| self.nodes.get(id))
            .map(|n| n.layer.alpha)
            .unwrap_or(256);

        let scaled_size = sx
            .zip(sy)
            .filter(|_| executable && image_action.is_scale())
            .map(|(w, h)| SizeU32 {
                width: w.round() as u32,
                height: h.round() as u32,
            });
        let scale_source_alpha = image_action.is_scale()
            && self
                .nodes
                .get(source)
                .is_some_and(|node| self.layer_pixel_alpha(&node.layer));
        if executable {
            if matches!(image_action, ImageAction::Merge | ImageAction::Merge2)
                && [sx, sy, x2, y2].iter().all(Option::is_none)
                && set.is_none()
                && set2.is_none()
                && set_str.is_none()
            {
                if let (Some(dest), Some(upper)) = (target.as_ref(), self.layer_surface(source)) {
                    let blend = crate::surface::merge::Blend {
                        second: image_action == ImageAction::Merge2,
                        offset: (
                            x.unwrap_or_default().round() as i64,
                            y.unwrap_or_default().round() as i64,
                        ),
                        src_alpha: source_layer_alpha.clamp(0, 256) as u32,
                        dst_alpha: target_layer_alpha.clamp(0, 256) as u32,
                    };
                    if self.update_surface(dest, None, SurfaceEdit::Merge(&upper, blend)) {
                        self.glyph_chains.remove(dest);
                        return;
                    }
                }
            }
            if let (Some(size), Some(dest)) = (scaled_size, target.as_ref()) {
                let region = match (x, y, x2, y2) {
                    (Some(x), Some(y), Some(x2), Some(y2)) if x <= x2 && y <= y2 => {
                        let coords = [x, y, x2, y2];
                        coords
                            .iter()
                            .all(|&v| f64::from(v as i32) == v)
                            .then(|| coords.map(|v| v as i32))
                    }
                    _ => None,
                };
                if let Some(source) = self.layer_surface_size(source) {
                    let skipped = match image_action {
                        ImageAction::Other("size4") => source.width / size.width == 0,
                        ImageAction::Other("size4ss") => {
                            size.width > source.width || size.height > source.height
                        }
                        _ => false,
                    };
                    if skipped {
                        self.next_texture_seq();
                        return;
                    }
                }

                let hundredths = (region.is_none() && region_from_fixed)
                    .then(|| [x, y, x2, y2])
                    .filter(|coords| coords.iter().all(Option::is_some))
                    .map(|coords| coords.map(|v| (v.unwrap_or_default() * 100.0).round() as i64))
                    .filter(|[left, top, right, bottom]| left <= right && top <= bottom);
                let edit = match image_action {
                    ImageAction::Other("size4") => SurfaceEdit::Size4(source, size, region, false),
                    ImageAction::Other("size4ss") => SurfaceEdit::Size4(source, size, region, true),
                    _ => {
                        if let Some(hundredths) = hundredths {
                            SurfaceEdit::ScaleHundredths(source, size, hundredths)
                        } else {
                            SurfaceEdit::Scale(
                                source,
                                size,
                                image_action.is_bilinear_scale(),
                                region,
                            )
                        }
                    }
                };
                if matches!(
                    image_action,
                    ImageAction::SizeNearest
                        | ImageAction::SizeBilinear
                        | ImageAction::Other("size4" | "size4ss")
                ) && (region.is_some()
                    || hundredths.is_some()
                    || [x, y, x2, y2].iter().all(Option::is_none))
                    && (1..=8192).contains(&size.width)
                    && (1..=8192).contains(&size.height)
                    && size.width * size.height <= 128 * 1024 * 1024 / 4
                    && self.update_surface(dest, None, edit)
                {
                    if let Some(node) = self.nodes.get_mut(dest) {
                        Arc::make_mut(&mut node.layer).alpha_aware = scale_source_alpha;
                    }
                    self.set_scaled_size(dest, size);
                    return;
                }
            }
            if let Some(paint) = set
                .as_ref()
                .filter(|_| target.as_ref() == Some(source))
                .and_then(EngineValue::as_int)
                .and_then(|value| crate::surface::Paint::new(&image_action, value))
            {
                let region = match (x, y, x2, y2) {
                    (None, None, None, None) => None,
                    _ => Some((
                        x.unwrap_or(0.0).round() as i64,
                        y.unwrap_or(0.0).round() as i64,
                        x2.unwrap_or(i64::MAX as f64).round() as i64,
                        y2.unwrap_or(i64::MAX as f64).round() as i64,
                    )),
                };
                if self.update_surface(
                    source,
                    paint_flag(&image_action, set.as_ref(), region_whole),
                    SurfaceEdit::Repaint(paint, region),
                ) {
                    return;
                }
            }
        }

        let resize_base = if executable && image_action.is_resize() {
            self.nodes.get(source).and_then(|n| {
                let w = self.query_layer_size(&n.layer, true).ok()?;
                let h = self.query_layer_size(&n.layer, false).ok()?;
                (w > 0 && h > 0).then_some((w as u32, h as u32))
            })
        } else {
            None
        };
        if executable && image_action.is_resize() {
            if let Some((base_w, base_h)) = resize_base {
                x = x.or(Some(0.0));
                y = y.or(Some(0.0));
                x2 = x2.or(Some(f64::from(base_w - 1)));
                y2 = y2.or(Some(f64::from(base_h - 1)));
                let (dx, dy, dx2, dy2) = (
                    x.map_or(0.0, |v| v.round()) as i64,
                    y.map_or(0.0, |v| v.round()) as i64,
                    x2.map_or(0.0, |v| v.round()) as i64,
                    y2.map_or(0.0, |v| v.round()) as i64,
                );
                let new_w = i64::from(base_w) + dx + dx2;
                let new_h = i64::from(base_h) + dy + dy2;
                let dest = target.clone().unwrap_or_else(|| source.clone());
                if new_w >= 1 && new_h >= 1 && new_w <= 0x2000 {
                    let flag = (dx > 0 || dy > 0 || dx2 > 0 || dy2 > 0).then_some(true);
                    if !self.nodes.contains_key(&dest)
                        && !self.create_cgact_target(&dest, TextureRef::SolidBlack1x1, None)
                    {
                        return;
                    }
                    if self.update_surface(
                        &dest,
                        flag,
                        SurfaceEdit::Resize(source, dx, dy, dx2, dy2),
                    ) {
                        self.resize_layer_record(&dest, new_w, new_h);
                        self.next_texture_seq();
                        return;
                    }
                    self.resize_layer_record(&dest, new_w, new_h);
                }
            }
        }
        let (texts, texts_signature) = if executable
            && explicit_target
            && target.as_ref() != Some(source)
            && image_action.reads_source_pixels()
        {
            self.source_text_snapshot(source)
        } else {
            (Vec::new(), 0)
        };
        self.push_image_log(ImageOp {
            seq,
            source: source.clone(),
            source2: None,
            source3: None,
            source_texture,
            target_base,
            target: target.clone(),
            texts,
            texts_signature,
            action,
            set,
            set2,
            set_str,
            sx,
            sy,
            x,
            y,
            x2,
            y2,
            region_from_fixed,
            alpha_aware,
            source_alpha: source_layer_alpha,
            target_alpha: target_layer_alpha,
            resize_base,
            status,
        });

        if image_action.is_meido() {
            let t = target.as_ref().unwrap_or(&source);
            if let Some(chain) = self.glyph_chains.get_mut(t) {
                chain.meido_seq = Some(seq);
            }
        }
        if let Some(value) = flag_effect {
            if let Some(node) = self.nodes.get_mut(source) {
                Arc::make_mut(&mut node.layer).alpha_aware = value;
            }
        }

        if let (Some(t), Some(size)) = (target.as_ref(), scaled_size) {
            if image_action.is_scale() {
                if let Some(node) = self.nodes.get_mut(t) {
                    Arc::make_mut(&mut node.layer).alpha_aware = scale_source_alpha;
                }
            }
            self.set_scaled_size(t, size);
        }
        if !executable {
            let reason = match status {
                OpStatus::Unimplemented(reason) => reason,
                OpStatus::Executable => unreachable!(),
            };

            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::IMAGEOP_UNSUPPORTED,
                    format!(
                        "image op `{name}` not executed: {reason}; only the raw arguments are recorded,\
                         keeping the layer's existing base image/processed result for drawing"
                    ),
                ),
            );
        } else {
            if color_only {
                return;
            }

            if keeps_text_on_composite {
                return;
            }
            if let Some(t) = target {
                self.clear_layer_texts(&t);
            }
        }
    }
}
