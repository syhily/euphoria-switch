use super::*;
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_image(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    layers: &HashMap<&LayerId, &Layer>,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    targets: &mut TargetSet,
    surfaces: &mut LayerSurfaces,
    contents: &mut Contents,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    text: &mut TextComposer,
    source_text_uploads: &mut TextUploads,
    acc: &mut Accum,
    writes: &mut SurfaceWrites<'_>,
    merge_patches: &mut MergePatches,
    chain_index: &mut BTreeMap<LayerId, usize>,
    pass_target: &LayerId,
    force_materialize: bool,
    image: &ImageOp,
    dead_writes: &BTreeSet<(LayerId, u64)>,
    force_bilinear_scale: bool,
    tuning: crate::core::RenderTuning,
) -> Result<(), String> {
    let target = image.target.as_ref().unwrap_or(&image.source);
    if target != pass_target {
        return Err("gfx.imageop.target.mismatch".to_string());
    }

    let target_fallback = if target == &image.source {
        image.source_texture.as_ref()
    } else if layers.contains_key(target) {
        None
    } else {
        image.target_base.as_ref().map(|base| &base.texture)
    };
    let token = base_token(frame, targets, layers, target, target_fallback);
    if surfaces.sync_base(target, token) {
        contents.remove(target);
        chain_index.insert(target.clone(), 0);
    }

    {
        let mut sync = |id: &LayerId, fallback: Option<&TextureRef>| {
            let token = base_token(frame, targets, layers, id, fallback);
            if surfaces.sync_base(id, token) {
                contents.remove(id);
                chain_index.insert(id.clone(), 0);
            }
        };
        sync(&image.source, image.source_texture.as_ref());
        if let Some(source2) = &image.source2 {
            sync(source2, None);
        }
        if let Some(source3) = &image.source3 {
            sync(source3, None);
        }
    }
    let resolve_started = std::time::Instant::now();
    let source = resolve_source(
        ctx,
        frame,
        layers,
        textures,
        gpu,
        targets,
        surfaces,
        contents,
        bases,
        &image.source,
        image.source_texture.as_ref(),
        image.seq,
        if image.action.is_scale() {
            "gfx.copy.source.missing"
        } else {
            "gfx.copy.source.gone"
        },
    )?;
    let source = if image.texts.is_empty() {
        source
    } else {
        source_with_texts(
            ctx,
            frame,
            layers,
            textures,
            gpu,
            pipelines,
            targets,
            surfaces,
            contents,
            text,
            source_text_uploads,
            acc,
            &image.source,
            image.source_texture.as_ref(),
            source,
            &image.texts,
            image.texts_signature,
        )?
    };
    let source2 = match &image.source2 {
        Some(id) => Some(resolve_source(
            ctx,
            frame,
            layers,
            textures,
            gpu,
            targets,
            surfaces,
            contents,
            bases,
            id,
            None,
            image.seq,
            "gfx.copy.source.gone",
        )?),
        None => None,
    };
    let source3 = match &image.source3 {
        Some(id) => Some(resolve_source(
            ctx,
            frame,
            layers,
            textures,
            gpu,
            targets,
            surfaces,
            contents,
            bases,
            id,
            None,
            image.seq,
            "gfx.copy.source.gone",
        )?),
        None => None,
    };
    let resolve_us = resolve_started.elapsed().as_micros() as u64;

    let source_hash = if &image.source == target {
        token
    } else {
        source.hash
    };
    let source2_hash = match &image.source2 {
        Some(id) if id == target => token,
        _ => source2.as_ref().map_or(0, |content| content.hash),
    };
    let source3_hash = match &image.source3 {
        Some(id) if id == target => token,
        _ => source3.as_ref().map_or(0, |content| content.hash),
    };
    let signature = image_signature(image, source_hash, source2_hash, source3_hash);
    let index = *chain_index.entry(target.clone()).or_insert(0);

    if !force_materialize
        && surfaces
            .applied_at(target, index)
            .is_some_and(|(seq, sig)| seq == image.seq && sig == signature)
    {
        *chain_index.get_mut(target).expect("inserted above") += 1;
        surfaces.note_reused_layer();
        return Ok(());
    }

    if !force_materialize && dead_writes.contains(&(target.clone(), image.seq)) {
        if surfaces.applied_len(target) > index {
            surfaces.truncate_applied(target, index);
        }
        surfaces.push_applied(target, (image.seq, signature));
        *chain_index.get_mut(target).expect("inserted above") += 1;
        surfaces.stats_mut().dead_writes += 1;
        return Ok(());
    }
    if surfaces.applied_len(target) > index {
        surfaces.truncate_applied(target, 0);
        surfaces.clear_content(target);
        contents.remove(target);
        *chain_index.get_mut(target).expect("inserted above") = 0;
    }
    let source_dims = (source.width, source.height, source.tex.id);
    let cpu_before = surfaces.stats().cpu_fallbacks;
    let op_started = std::time::Instant::now();
    apply_image_pixels(
        ctx,
        frame,
        layers,
        textures,
        gpu,
        pipelines,
        targets,
        surfaces,
        contents,
        bases,
        writes,
        merge_patches,
        target,
        image,
        source,
        source2,
        source3,
        force_bilinear_scale,
        tuning,
    )?;
    let op_us = op_started.elapsed().as_micros() as u64;

    if op_us >= SLOW_OP_WARN_US
        || resolve_us >= SLOW_OP_WARN_US
        || (op_us >= SLOW_OP_TRACE_US && tuning.tick_split)
    {
        log::warn!(
            target: "yu-kernel",
            "[slowop] action={} target={} src={}x{} tex={} resolve={}us cpu_fb={} total={}us",
            image.action.name(),
            target.display(),
            source_dims.0,
            source_dims.1,
            source_dims.2,
            resolve_us,
            surfaces.stats().cpu_fallbacks.saturating_sub(cpu_before),
            op_us
        );
    }
    surfaces.push_applied(target, (image.seq, signature));
    *chain_index.get_mut(target).expect("inserted above") += 1;
    Ok(())
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_image_pixels(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    layers: &HashMap<&LayerId, &Layer>,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    targets: &mut TargetSet,
    surfaces: &mut LayerSurfaces,
    contents: &mut Contents,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    writes: &mut SurfaceWrites<'_>,
    merge_patches: &mut MergePatches,
    target: &LayerId,
    image: &ImageOp,
    source: Content,
    source2: Option<Content>,
    source3: Option<Content>,
    force_bilinear_scale: bool,
    tuning: crate::core::RenderTuning,
) -> Result<(), String> {
    let target_fallback = if target == &image.source {
        image.source_texture.as_ref()
    } else {
        None
    };

    let live_texture = layers.get(target).map(|layer| &layer.texture);

    let replayed_snapshot = target_fallback.filter(|t| matches!(t, TextureRef::Snapshot(_)));
    if let Some(base) = replayed_snapshot.or(live_texture) {
        if !contents.base_matches(target, Some(base)) {
            contents.remove(target);
        }
        contents.set_base(target, base.clone());
    } else {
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
            if !contents.base_matches(target, Some(&base)) {
                contents.remove(target);
            }
            contents.set_base(target, base);
        }
    }
    let uses_region = image.action.is_scale()
        || image.action.is_resize()
        || matches!(
            image.action,
            ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
        );
    let region = if uses_region {
        match (image.x, image.y, image.x2, image.y2) {
            (Some(x), Some(y), Some(x2), Some(y2)) => {
                if image.region_from_fixed {
                    Some((x.round(), y.round(), x2.round(), y2.round()))
                } else {
                    Some((x, y, x2, y2))
                }
            }
            (None, None, None, None) => None,
            _ => return Err("gfx.imageop.region.partial".to_string()),
        }
    } else {
        None
    };
    let int_region = region.map(|(x, y, x2, y2)| {
        (
            x.round() as i64,
            y.round() as i64,
            x2.round() as i64,
            y2.round() as i64,
        )
    });

    if image.action.is_scale() {
        let (Some(dw), Some(dh)) = (image.sx, image.sy) else {
            return Err("gfx.imageop.size.missing".to_string());
        };
        if dw <= 0.0 || dh <= 0.0 || dw < 1.0 || dh < 1.0 {
            return Ok(());
        }
        if image.region_from_fixed {
            let hundredths = |value: f64| (value * 100.0).round() as i64;
            let asset = source_asset_key(frame, &image.source)
                .and_then(|key| textures.resolve_shared(key).ok());
            if let Some(asset) = asset {
                let scaled = crate::core::scale_region_hundredths(
                    &asset,
                    dw.round() as u32,
                    dh.round() as u32,
                    [
                        hundredths(image.x.unwrap_or(0.0)),
                        hundredths(image.y.unwrap_or(0.0)),
                        hundredths(image.x2.unwrap_or(0.0)),
                        hundredths(image.y2.unwrap_or(0.0)),
                    ],
                    yu_gfx::ScaleProfile::default(),
                );
                let id = gpu
                    .upload(
                        ctx,
                        scaled.width,
                        scaled.height,
                        &scaled.rgba,
                        "fixed-region scale",
                    )
                    .map_err(|diag| diag.code.to_string())?;
                let uploaded = gpu
                    .get(id)
                    .ok_or_else(|| "gpu.upload_missing".to_string())?;
                let tex = Rc::new(TexRef {
                    id,
                    width: uploaded.width,
                    height: uploaded.height,
                    texture: uploaded.texture.clone(),
                    view: uploaded.view.clone(),
                });
                let content = Content::identity(tex, surfaces.bump_hash());
                contents.remove(target);
                surfaces.set_content(target, content.clone());
                contents.insert(target.clone(), content);
                return Ok(());
            }
        }
        let uv = match region {
            Some((x0, y0, x1, y1)) => {
                let sw = source.width.max(1) as f64;
                let sh = source.height.max(1) as f64;
                let outer = [
                    (x0 / sw) as f32,
                    (y0 / sh) as f32,
                    ((x1 + 1.0) / sw) as f32,
                    ((y1 + 1.0) / sh) as f32,
                ];
                LayerSurfaces::compose_uv(source.uv, outer)
            }
            None => source.uv,
        };
        let hash = surfaces.bump_hash();
        let content = Content {
            tex: source.tex,
            uv,
            width: dw.round() as u32,
            height: dh.round() as u32,
            bilinear: image.action.is_bilinear_scale() || force_bilinear_scale,
            display: Some((dw, dh)),
            hash,
        };

        contents.remove(target);
        surfaces.set_sampled(target, content.clone());
        contents.insert(target.clone(), content);
        surfaces.stats_mut().surface_passes += 0;
        return Ok(());
    }

    if matches!(
        image.action,
        ImageAction::Horizontal | ImageAction::Vertical
    ) {
        let mut uv = source.uv;
        match image.action {
            ImageAction::Horizontal => uv.swap(0, 2),
            _ => uv.swap(1, 3),
        }
        let hash = surfaces.bump_hash();
        let content = Content {
            tex: source.tex,
            uv,
            width: source.width,
            height: source.height,
            bilinear: false,
            display: source.display,
            hash,
        };
        contents.remove(target);
        surfaces.set_sampled(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }

    let is_t2 = matches!(&image.action, ImageAction::Other("transition2"));
    let anchored = is_t2
        || (matches!(&image.action, ImageAction::Other("transition"))
            && (image.x.is_some() || image.y.is_some()));
    if anchored {
        let Some(to) = source2.as_ref() else {
            return Err("gfx.imageop.source.missing".to_string());
        };

        let base_content = match contents.get(target).cloned() {
            Some(content) => content,
            None => resolve_target_base(
                ctx,
                frame,
                layers,
                textures,
                gpu,
                targets,
                target,
                bases,
                target_fallback,
                image.target_base.as_ref(),
                None,
            )?,
        };
        let base = materialize(
            ctx,
            pipelines,
            surfaces,
            writes,
            &base_content,
            "transition base",
        )?;
        if base.width == 0 || base.height == 0 {
            return Ok(());
        }
        let from = materialize(ctx, pipelines, surfaces, writes, &source, "transition from")?;
        let to_m = materialize(ctx, pipelines, surfaces, writes, to, "transition to")?;
        let mask = if is_t2 {
            let Some(mask) = source3.as_ref() else {
                return Err("gfx.imageop.source.missing".to_string());
            };
            materialize(ctx, pipelines, surfaces, writes, mask, "transition mask")?
        } else {
            to_m.clone()
        };
        let dx = image.x.map_or(0, |v| v.round() as i32);
        let dy = image.y.map_or(0, |v| v.round() as i32);
        let set = image
            .set
            .as_ref()
            .and_then(|v| v.as_int())
            .unwrap_or(0)
            .clamp(0, 256) as i32;
        let set2 = image
            .set2
            .as_ref()
            .and_then(|v| v.as_int())
            .unwrap_or(0)
            .clamp(0, 256) as i32;
        let out = surfaces.acquire(ctx, base.width, base.height, "transition anchored surface")?;
        pipelines
            .ensure_anchor_transition_pipeline(ctx)
            .map_err(|d| d.code.to_string())?;
        let bind = pipelines
            .create_anchor_transition_bind_group(
                ctx,
                &base.tex.view,
                &from.tex.view,
                &to_m.tex.view,
                &mask.tex.view,
                u32::from(is_t2),
                dx,
                dy,
                set,
                set2,
            )
            .map_err(|diag| diag.code.to_string())?;
        writes.fullscreen(&out, bind, AuxPipeline::Transition);
        surfaces.stats_mut().surface_passes += 1;
        let content = finish_content(
            surfaces,
            out,
            base.width,
            base.height,
            base_content.display,
            None,
        );
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }

    if matches!(&image.action, ImageAction::Other("transition")) {
        let Some(to) = source2 else {
            return Err("gfx.imageop.source.missing".to_string());
        };
        let blend = image
            .set
            .as_ref()
            .and_then(|value| value.as_int())
            .unwrap_or(0);

        let target_base = match contents.get(target).cloned() {
            Some(content) => content,
            None => resolve_target_base(
                ctx,
                frame,
                layers,
                textures,
                gpu,
                targets,
                target,
                bases,
                target_fallback,
                image.target_base.as_ref(),
                None,
            )?,
        };
        let f = (blend.clamp(0, 255) as u32) + 1;
        if target_base.width == 0 || target_base.height == 0 || to.width == 0 || to.height == 0 {
            return Ok(());
        }

        let target_size = (target_base.width, target_base.height);
        if to.is_identity()
            && target_size == (to.width, to.height)
            && (f >= 256 || source.tex.id == to.tex.id)
        {
            let content = finish_content(
                surfaces,
                to.tex.clone(),
                to.width,
                to.height,
                target_base.display,
                None,
            );
            surfaces.set_content(target, content.clone());
            contents.insert(target.clone(), content);
            surfaces.stats_mut().transitions_elided += 1;
            return Ok(());
        }
        let out = surfaces.acquire(ctx, target_size.0, target_size.1, "transition surface")?;

        if tuning.trans_debug {
            log::warn!(
                target: "yu-render",
                "[trans] id={} from={}x{} h={} to={}x{} h={} set={} k={}",
                target.display(),
                source.width,
                source.height,
                source.hash,
                to.width,
                to.height,
                to.hash,
                blend,
                f
            );
        }
        pipelines
            .ensure_lerp_pipeline(ctx)
            .map_err(|d| d.code.to_string())?;
        let bind = pipelines
            .create_lerp_bind_group(ctx, &source.tex.view, &to.tex.view, f, target_size.0)
            .map_err(|diag| diag.code.to_string())?;
        writes.fullscreen(&out, bind, AuxPipeline::Lerp);
        surfaces.stats_mut().surface_passes += 1;
        let content = finish_content(
            surfaces,
            out,
            target_size.0,
            target_size.1,
            target_base.display,
            None,
        );
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }

    if image.action.is_layer_composite() {
        let dx = image.x.map_or(0, |v| v.round() as i32);
        let dy = image.y.map_or(0, |v| v.round() as i32);

        let lower_content = match contents.get(target).cloned() {
            Some(content) => content,
            None => resolve_target_base(
                ctx,
                frame,
                layers,
                textures,
                gpu,
                targets,
                target,
                bases,
                target_fallback,
                image.target_base.as_ref(),
                None,
            )?,
        };
        let upper_content = materialize(ctx, pipelines, surfaces, writes, &source, "merge upper")?;
        let lower = materialize(
            ctx,
            pipelines,
            surfaces,
            writes,
            &lower_content,
            "merge lower",
        )?;
        let (width, height) = (lower.width, lower.height);
        if width == 0 || height == 0 {
            return Ok(());
        }

        if image.action == ImageAction::Other("mask_alpha")
            && (lower.tex.width != upper_content.tex.width
                || lower.tex.height != upper_content.tex.height)
        {
            return Err("gfx.mask.size.mismatch".to_string());
        }

        let src_la = u32::try_from(image.source_alpha.clamp(0, 256)).unwrap_or(256);
        if image.action == ImageAction::Merge && merge_patches.eligible.contains(target) {
            if let Some((origin, extent)) = merge_patch_rect(
                (width, height),
                (upper_content.width, upper_content.height),
                (dx, dy),
            ) {
                let reuse = merge_patches.private.get(target) == Some(&lower.tex.id);
                let out = if reuse {
                    lower.tex.clone()
                } else {
                    surfaces.acquire(ctx, width, height, "merge private surface")?
                };
                let patch = match merge_patches.patches.get(&extent) {
                    Some(hit) => hit.clone(),
                    None => {
                        let tex = surfaces.acquire(ctx, extent.0, extent.1, "merge patch")?;
                        merge_patches.patches.insert(extent, tex.clone());
                        tex
                    }
                };
                pipelines
                    .ensure_layer_merge_pipeline(ctx)
                    .map_err(|d| d.code.to_string())?;
                let bind = pipelines
                    .create_layer_merge_bind_group(
                        ctx,
                        &out.view,
                        &upper_content.tex.view,
                        src_la,
                        256,
                        origin,
                        dx,
                        dy,
                    )
                    .map_err(|d| d.code.to_string())?;
                if !reuse {
                    push_blit(
                        writes,
                        "merge private base",
                        &lower.tex,
                        &out,
                        (0, 0),
                        (0, 0),
                        width,
                        height,
                    )?;
                    surfaces.stats_mut().blits += 1;
                }
                writes.fullscreen(&patch, bind, AuxPipeline::LayerMerge);
                push_blit(
                    writes,
                    "merge patch",
                    &patch,
                    &out,
                    (0, 0),
                    origin,
                    extent.0,
                    extent.1,
                )?;
                let stats = surfaces.stats_mut();
                stats.surface_passes += 1;
                stats.blits += 1;
                stats.merge_patch_draws += 1;
                stats.merge_pixels += u64::from(extent.0) * u64::from(extent.1);
                merge_patches.private.insert(target.clone(), out.id);
                let content = finish_content(surfaces, out, width, height, lower.display, None);
                surfaces.set_content(target, content.clone());
                contents.insert(target.clone(), content);
                return Ok(());
            }
        }
        let out = surfaces.acquire(ctx, width, height, "merge surface")?;

        let dst_la = u32::try_from(image.target_alpha.clamp(0, 256)).unwrap_or(256);

        let (bind, pipeline) = if image.action == ImageAction::Merge {
            pipelines
                .ensure_layer_merge_pipeline(ctx)
                .map_err(|d| d.code.to_string())?;
            (
                pipelines
                    .create_layer_merge_bind_group(
                        ctx,
                        &lower.tex.view,
                        &upper_content.tex.view,
                        src_la,
                        256,
                        (0, 0),
                        dx,
                        dy,
                    )
                    .map_err(|diag| diag.code.to_string())?,
                AuxPipeline::LayerMerge,
            )
        } else {
            let mode = match image.action {
                ImageAction::Merge2 => 0,
                ImageAction::Other("xor") => 1,

                ImageAction::Other("mask_alpha") => 3,
                _ => 2,
            };
            pipelines
                .ensure_composite_pipeline(ctx)
                .map_err(|d| d.code.to_string())?;
            let bg = pipelines
                .create_composite_bind_group(
                    ctx,
                    &lower.tex.view,
                    &upper_content.tex.view,
                    mode,
                    src_la,
                    dst_la,
                    dx,
                    dy,
                )
                .map_err(|diag| diag.code.to_string())?;
            (bg, AuxPipeline::Composite)
        };
        writes.fullscreen(&out, bind, pipeline);
        let stats = surfaces.stats_mut();
        stats.surface_passes += 1;
        if image.action == ImageAction::Merge {
            stats.merge_pixels += u64::from(width) * u64::from(height);
        }
        let content = finish_content(surfaces, out, width, height, lower.display, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }

    if matches!(
        image.action,
        ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3
    ) {
        let Some(set) = image.set.as_ref().and_then(|value| value.as_int()) else {
            return Err("gfx.imageop.set.missing".to_string());
        };
        let current = match contents.get(target).cloned() {
            Some(content) => content,
            None => resolve_target_base(
                ctx,
                frame,
                layers,
                textures,
                gpu,
                targets,
                target,
                bases,
                target_fallback,
                image.target_base.as_ref(),
                None,
            )?,
        };
        let alpha_only = matches!(image.action, ImageAction::RectPaint2);
        let replaces = int_region.is_none() && !alpha_only;
        let display = current.display;

        let base = if replaces {
            None
        } else {
            Some(materialize(
                ctx,
                pipelines,
                surfaces,
                writes,
                &current,
                "paint base",
            )?)
        };
        let (width, height) = base
            .as_ref()
            .map(|base| (base.width, base.height))
            .unwrap_or((current.width, current.height));
        let out = surfaces.acquire(ctx, width, height, "paint surface")?;
        writes.remember(&out);
        if !replaces {
            let base = base
                .as_ref()
                .expect("a partial-layer replace must have a base surface");
            let mut pass = PlannedPass {
                target: Some(PlannedTarget::Commands),
                ..PlannedPass::default()
            };
            pass.clear_targets.push(out.id);
            writes.passes.push(pass);
            push_blit(
                writes,
                "paint",
                &base.tex,
                &out,
                (0, 0),
                (0, 0),
                width,
                height,
            )?;
        }
        let (x0, y0, x1, y1) = match int_region {
            Some(region) => region,
            None => (0, 0, i64::from(width) - 1, i64::from(height) - 1),
        };
        let x0 = x0.max(0) as u32;
        let y0 = y0.max(0) as u32;
        let x1 = x1.min(i64::from(width) - 1);
        let y1 = y1.min(i64::from(height) - 1);
        if x1 >= i64::from(x0) && y1 >= i64::from(y0) {
            let (x1, y1) = (x1 as u32, y1 as u32);
            let set = set as u32;
            let color: [f32; 4] = match image.action {
                ImageAction::RectPaint => [
                    ((set >> 16) & 0xff) as f32 / 255.0,
                    ((set >> 8) & 0xff) as f32 / 255.0,
                    (set & 0xff) as f32 / 255.0,
                    1.0,
                ],
                ImageAction::RectPaint2 => [0.0, 0.0, 0.0, (set & 0xff) as f32 / 255.0],
                _ => [
                    ((set >> 16) & 0xff) as f32 / 255.0,
                    ((set >> 8) & 0xff) as f32 / 255.0,
                    (set & 0xff) as f32 / 255.0,
                    ((set >> 24) & 0xff) as f32 / 255.0,
                ],
            };
            if replaces {
                let mut pass = PlannedPass {
                    target: Some(PlannedTarget::Commands),
                    ..PlannedPass::default()
                };
                pass.clear_colors.push((out.id, color));
                writes.passes.push(pass);
                surfaces.stats_mut().surface_passes += 1;
            } else {
                pipelines
                    .ensure_paint_pipeline(ctx, alpha_only)
                    .map_err(|d| d.code.to_string())?;
                pipelines
                    .ensure_paint_bind_group(ctx, alpha_only, color)
                    .map_err(|diag| diag.code.to_string())?;
                let first_vertex = writes.vertices.len() as u32;
                push_quad(
                    writes.vertices,
                    width,
                    height,
                    f64::from(x0),
                    f64::from(y0),
                    x1 - x0 + 1,
                    y1 - y0 + 1,
                    1.0,
                );
                let mut pass = PlannedPass {
                    target: Some(PlannedTarget::Commands),
                    first_vertex,
                    ..PlannedPass::default()
                };
                pass.paints.push(PaintCmd {
                    target_id: out.id,
                    alpha_only,
                    color: color.map(f32::to_bits),
                    first_vertex,
                });
                writes.passes.push(pass);
                surfaces.stats_mut().surface_passes += 1;
            }
        } else {
            surfaces.stats_mut().surface_passes += 0;
        }
        let content = finish_content(surfaces, out, width, height, display, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }

    let filter_from_source = image.target.as_ref().is_some_and(|t| t != &image.source)
        && image.action.is_in_place_filter();
    let current = if filter_from_source {
        match contents.get(&image.source).cloned() {
            Some(content) => content,
            None => resolve_target_base(
                ctx,
                frame,
                layers,
                textures,
                gpu,
                targets,
                &image.source,
                bases,
                image.source_texture.as_ref(),
                None,
                image.resize_base,
            )?,
        }
    } else {
        match contents.get(target).cloned() {
            Some(content) => content,
            None => resolve_target_base(
                ctx,
                frame,
                layers,
                textures,
                gpu,
                targets,
                target,
                bases,
                target_fallback,
                image.target_base.as_ref(),
                image.resize_base,
            )?,
        }
    };

    if image.action.name() == "diffusion"
        && image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0) / 2 <= 0
    {
        return Ok(());
    }
    let base = materialize(ctx, pipelines, surfaces, writes, &current, "image base")?;
    let mode = match &image.action {
        ImageAction::Reverse => Some(0i32),
        ImageAction::Vertical => Some(2),
        ImageAction::Other("meido") => Some(3),
        ImageAction::Other("saido") => Some(4),
        ImageAction::Other("akarusa") => Some(5),
        ImageAction::Other("mono") => Some(6),
        ImageAction::Other("sepia") => Some(7),
        ImageAction::Other("mosaic") => Some(8),
        ImageAction::Rotation | ImageAction::Other("rotation2") => Some(9),

        ImageAction::Other("raster") => Some(16),
        ImageAction::Other("raster2") => Some(17),
        ImageAction::Other("raster3") => Some(18),
        ImageAction::Other("whirlpool") => Some(19),
        _ => None,
    };

    if image.action.name() == "diffusion" {
        let (width, height) = (base.width, base.height);
        let passes = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0) / 2;
        if passes <= 0 || width < 2 || height < 2 {
            return Ok(());
        }
        let (x1, y1) = (i64::from(width) - 1, i64::from(height) - 1);
        let rows = (y1 + 1) / 2;
        pipelines
            .ensure_transform_pipeline(ctx)
            .map_err(|d| format!("{}: {}", d.code, d.detail))?;
        let mut current = base.tex.clone();
        for it in 0..passes {
            let nx = (x1 - it + 1) / 2;
            if nx <= 0 {
                break;
            }
            for dir in 0..2u32 {
                let out = surfaces.acquire(ctx, width, height, "diffusion pass")?;
                let base_k = surfaces.diffusion_blocks();
                let bind = pipelines
                    .create_transform_bind_group_n(
                        ctx,
                        &current.view,
                        [20, 0, 0, 0],
                        [0.0; 4],
                        [dir, it as u32, base_k, nx as u32],
                    )
                    .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
                writes.fullscreen(&out, bind, AuxPipeline::Transform);
                surfaces.stats_mut().surface_passes += 1;
                surfaces.advance_diffusion_blocks((rows * nx) as u32);
                current = out;
            }
        }
        let content = finish_content(surfaces, current, width, height, base.display, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }

    let blur = matches!(
        &image.action,
        ImageAction::Other("blur" | "blur2" | "blur3" | "blur4" | "blur5" | "blur6")
    );
    if blur {
        let (width, height) = (base.width, base.height);
        if width == 0 || height == 0 {
            return Ok(());
        }
        let radius = image
            .set
            .as_ref()
            .and_then(|v| v.as_int())
            .unwrap_or(0)
            .max(1) as i32;
        pipelines
            .ensure_transform_pipeline(ctx)
            .map_err(|d| format!("{}: {}", d.code, d.detail))?;
        let mid = surfaces.acquire(ctx, width, height, "blur horizontal")?;
        let out = surfaces.acquire(ctx, width, height, "blur vertical")?;
        let bind_x = pipelines
            .create_transform_bind_group(ctx, &base.tex.view, [10, radius, 0, 0], [0.0; 4])
            .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
        writes.fullscreen(&mid, bind_x, AuxPipeline::Transform);
        let bind_y = pipelines
            .create_transform_bind_group(ctx, &mid.view, [11, radius, 0, 0], [0.0; 4])
            .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
        writes.fullscreen(&out, bind_y, AuxPipeline::Transform);
        surfaces.stats_mut().surface_passes += 2;
        let content = finish_content(surfaces, out, width, height, base.display, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }
    if let Some(mode) = mode {
        let (width, height) = (base.width, base.height);
        if width == 0 || height == 0 {
            return Ok(());
        }
        let set = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0) as i32;
        let set2 = image.set2.as_ref().and_then(|v| v.as_int()).unwrap_or(0) as i32;
        let out = surfaces.acquire(ctx, width, height, "filter surface")?;
        pipelines
            .ensure_transform_pipeline(ctx)
            .map_err(|d| format!("{}: {}", d.code, d.detail))?;

        let n = if mode == 19 {
            let hyp = (f64::from(width)).powi(2) + (f64::from(height)).powi(2);
            let maxr = ((hyp.sqrt() + 1.0) * 0.5 + 1.0).max(1.0) as u32;
            [maxr, 0, 0, 0]
        } else {
            [0; 4]
        };
        let m = if mode == 9 {
            let deg = f64::from(set).rem_euclid(360.0);
            let (sin, cos) = deg.to_radians().sin_cos();
            let cx = (f64::from(width) - 1.0) / 2.0;
            let cy = (f64::from(height) - 1.0) / 2.0;
            [sin as f32, cos as f32, cx as f32, cy as f32]
        } else {
            [0.0, 0.0, 0.0, 0.0]
        };
        let bind = pipelines
            .create_transform_bind_group_n(ctx, &base.tex.view, [mode, set, set2, 0], m, n)
            .map_err(|diag| format!("{}: {}", diag.code, diag.detail))?;
        writes.fullscreen(&out, bind, AuxPipeline::Transform);
        surfaces.stats_mut().surface_passes += 1;
        let content = finish_content(surfaces, out, width, height, base.display, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }
    if image.action.is_resize() {
        let (x, y, x2, y2) = (
            image.x.unwrap_or(0.0).round() as i64,
            image.y.unwrap_or(0.0).round() as i64,
            image.x2.unwrap_or(0.0).round() as i64,
            image.y2.unwrap_or(0.0).round() as i64,
        );
        let new_w = i64::from(base.width) + x + x2;
        let new_h = i64::from(base.height) + y + y2;
        if new_w < 1 || new_h < 1 {
            return Err("gfx.imageop.resize.invalid".to_string());
        }
        if new_w > 0x2000 {
            return Err("gfx.imageop.resize.too_large".to_string());
        }
        let (new_w, new_h) = (new_w as u32, new_h as u32);
        let out = surfaces.acquire(ctx, new_w, new_h, "resize surface")?;
        writes.remember(&out);
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };

        pass.clear_colors
            .push((out.id, [128.0 / 255.0, 128.0 / 255.0, 128.0 / 255.0, 0.0]));
        writes.passes.push(pass);
        let (sx0, sy0) = ((-x).max(0), (-y).max(0));
        let (dx0, dy0) = (x.max(0), y.max(0));
        let copy_w = (i64::from(base.width) - sx0).min(i64::from(new_w) - dx0);
        let copy_h = (i64::from(base.height) - sy0).min(i64::from(new_h) - dy0);
        if copy_w > 0 && copy_h > 0 {
            push_blit(
                writes,
                "resize",
                &base.tex,
                &out,
                (sx0 as u32, sy0 as u32),
                (dx0 as u32, dy0 as u32),
                copy_w as u32,
                copy_h as u32,
            )?;
        }
        surfaces.stats_mut().blits += 1;
        let content = finish_content(surfaces, out, new_w, new_h, base.display, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }
    if image.action.is_trim() {
        let set = image
            .set
            .as_ref()
            .and_then(|value| value.as_int())
            .unwrap_or(0);
        let (width, height) = (base.width, base.height);

        let asset_key = source_asset_key(frame, target).or_else(|| {
            let key = gpu.asset_key_for_id(base.tex.id)?;
            textures.resident(key).then_some(key)
        });
        let bounds = match asset_key {
            Some(key) => match textures.trim_bounds(key, set) {
                Some(b) => (
                    i64::from(b.0),
                    i64::from(b.1),
                    i64::from(b.2),
                    i64::from(b.3),
                ),

                None => return Ok(()),
            },
            None => {
                let key = (base.tex.id, base.hash, set);
                if let Some(hit) = surfaces.content_trim_bounds(key) {
                    let Some(b) = hit else {
                        return Ok(());
                    };
                    b
                } else {
                    let bounds = crate::wgpu::readback::trim_bounds(
                        ctx,
                        &base.tex.texture,
                        width,
                        height,
                        set,
                    )
                    .map_err(|diag| diag.code.to_string())?;
                    surfaces.stats_mut().cpu_fallbacks += 1;
                    surfaces.set_content_trim_bounds(
                        key,
                        bounds.map(|(x0, y0, x1, y1)| {
                            (i64::from(x0), i64::from(y0), i64::from(x1), i64::from(y1))
                        }),
                    );
                    let Some(b) = bounds else {
                        return Ok(());
                    };
                    (
                        i64::from(b.0),
                        i64::from(b.1),
                        i64::from(b.2),
                        i64::from(b.3),
                    )
                }
            }
        };
        let (x0, y0, x1, y1) = bounds;
        let (new_w, new_h) = ((x1 - x0 + 1) as u32, (y1 - y0 + 1) as u32);
        let out = surfaces.acquire(ctx, new_w, new_h, "trim surface")?;
        writes.remember(&out);
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };
        pass.clear_targets.push(out.id);
        writes.passes.push(pass);
        push_blit(
            writes,
            "trim",
            &base.tex,
            &out,
            (x0 as u32, y0 as u32),
            (0, 0),
            new_w,
            new_h,
        )?;
        surfaces.stats_mut().blits += 1;
        let content = finish_content(surfaces, out, new_w, new_h, None, None);
        surfaces.set_content(target, content.clone());
        contents.insert(target.clone(), content);
        return Ok(());
    }
    Err("gfx.imageop.unsupported".to_string())
}
