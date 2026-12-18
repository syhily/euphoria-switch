use super::*;

pub(crate) fn text_signature(
    draws: &[&yu_gfx::TextDraw],
    layout: Option<&yu_gfx::TextLayoutFrame>,
    dims: (u32, u32),
) -> u64 {
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    fnv_mix(&mut hash, u64::from(dims.0));
    fnv_mix(&mut hash, u64::from(dims.1));
    for draw in draws {
        fnv_bytes(&mut hash, &draw.bytes);
        fnv_mix(&mut hash, draw.x as u64);
        fnv_mix(&mut hash, draw.y as u64);
        fnv_mix(&mut hash, draw.set as u64);
        fnv_mix(&mut hash, draw.bno.map_or(u64::MAX, |v| v as u64));
        fnv_mix(&mut hash, u64::from(draw.style.color));
        fnv_mix(&mut hash, draw.style.size_x as u64);
        fnv_mix(&mut hash, draw.style.size_y as u64);
        fnv_mix(&mut hash, u64::from(draw.style.bold));
        fnv_mix(&mut hash, u64::from(draw.style.antialias));
        fnv_mix(&mut hash, draw.style.draw_mode as u64);
        fnv_mix(&mut hash, draw.style.gradation as u64);
        if let Some(name) = &draw.style.name {
            fnv_bytes(&mut hash, name);
        }
        fnv_mix(&mut hash, draw.style.font_no.map_or(u64::MAX, |v| v as u64));
        if let Some(image) = &draw.image {
            fnv_bytes(&mut hash, &image.asset);
            fnv_mix(&mut hash, u64::from(image.width));
            fnv_mix(&mut hash, u64::from(image.height));
            fnv_mix(&mut hash, image.tint.map_or(u64::MAX, u64::from));

            if let Some((cx, cy, cw, ch)) = image.cell {
                fnv_mix(&mut hash, u64::from(cx));
                fnv_mix(&mut hash, u64::from(cy));
                fnv_mix(&mut hash, u64::from(cw));
                fnv_mix(&mut hash, u64::from(ch));
            } else {
                fnv_mix(&mut hash, u64::MAX);
            }
        }
    }
    if let Some(layout) = layout {
        fnv_mix(&mut hash, layout.glyphs.len() as u64);
        fnv_mix(&mut hash, layout.origin.0 as u64);
        fnv_mix(&mut hash, layout.origin.1 as u64);
        for glyph in &layout.glyphs {
            fnv_bytes(&mut hash, &glyph.bytes);
            fnv_mix(&mut hash, u64::from(glyph.width as u16));
            fnv_mix(&mut hash, u64::from(glyph.height as u16));
            fnv_mix(&mut hash, u64::from(glyph.style.fg));
            fnv_mix(&mut hash, u64::from(glyph.style.bg));
            fnv_mix(&mut hash, u64::from(glyph.style.antialias as u8));
            fnv_mix(&mut hash, u64::from(glyph.style.gradation));
            fnv_mix(&mut hash, u64::from(glyph.style.bold as u8));
            fnv_mix(&mut hash, u64::from(glyph.draw_mode));
            fnv_mix(&mut hash, u64::from(glyph.bno));
            fnv_mix(&mut hash, glyph.x as u64);
            fnv_mix(&mut hash, glyph.y as u64);
            fnv_mix(&mut hash, u64::from(glyph.full));
        }
        fnv_mix(&mut hash, layout.style.size_x as u64);
        fnv_mix(&mut hash, layout.style.size_y as u64);
        fnv_mix(&mut hash, u64::from(layout.style.color));
        fnv_mix(&mut hash, layout.style.draw_mode as u64);
    }
    hash
}

pub(crate) fn text_images_for_draws(
    textures: &mut TextureStore,
    draws: &[&yu_gfx::TextDraw],
) -> BTreeMap<Vec<u8>, Rc<Texture>> {
    let mut images = BTreeMap::new();
    for draw in draws {
        let Some(image) = &draw.image else {
            continue;
        };
        if images.contains_key(&image.asset) {
            continue;
        }

        if let Ok(texture) = textures.resolve_shared(&image.asset) {
            images.insert(image.asset.clone(), texture);
        }
    }
    images
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_text(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    layers: &HashMap<&LayerId, &Layer>,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    surfaces: &mut LayerSurfaces,
    contents: &mut Contents,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    text_uploads: &mut TextUploads,
    text: &mut TextComposer,
    acc: &mut Accum,
    targets: &TargetSet,
    text_gpu: &mut Option<crate::wgpu::text_gpu::TextGpuRenderer>,
    text_jobs: &mut Vec<crate::wgpu::text_gpu::TextGpuJob>,
    tuning: crate::core::RenderTuning,
) -> (u64, CpuBaseInfo, TextGpuStats) {
    let mut cpu_base_us = 0u64;
    let mut cpu_info = CpuBaseInfo::default();
    let mut gpu_stats = TextGpuStats::default();
    let mut ids: BTreeSet<LayerId> = frame.text_draws.iter().map(|d| d.target.clone()).collect();
    if let Some(layout) = &frame.text_layout {
        if let Some(target) = &layout.target {
            ids.insert(target.clone());
        }
    }

    let mut draws_by_target: HashMap<&LayerId, Vec<&yu_gfx::TextDraw>> = HashMap::new();
    for draw in frame.text_draws.iter() {
        draws_by_target.entry(&draw.target).or_default().push(draw);
    }
    for id in ids {
        let Some(layer) = layers.get(&id).copied() else {
            note_text_diag(acc, format!("text.layer_missing: {}", id.display()));
            continue;
        };
        if !layer.visible {
            continue;
        }
        let draws: &[&yu_gfx::TextDraw] =
            draws_by_target.get(&id).map(Vec::as_slice).unwrap_or(&[]);
        let layout = frame
            .text_layout
            .as_ref()
            .filter(|l| l.target.as_ref() == Some(&id));
        let revision = frame.text_revisions.get(&id).copied().unwrap_or(0);
        let mut raw = match surfaces
            .raw_content(&id)
            .or_else(|| contents.for_layer(&id, &layer.texture).cloned())
        {
            Some(content) => content,
            None => match resolve_source(
                ctx,
                frame,
                layers,
                textures,
                gpu,
                targets,
                surfaces,
                contents,
                bases,
                &id,
                None,
                u64::MAX,
                "gfx.copy.source.gone",
            ) {
                Ok(content) => content,
                Err(reason) => {
                    note_text_diag(acc, format!("text.layer_base: {reason}"));
                    continue;
                }
            },
        };

        if matches!(layer.texture, yu_gfx::TextureRef::SolidBlack1x1) {
            if let Some(size) = layer.image_size() {
                if size.width > 0
                    && size.height > 0
                    && (raw.width != size.width || raw.height != size.height)
                {
                    raw.width = size.width;
                    raw.height = size.height;
                    raw.bilinear = false;
                }
            }
        }
        if raw.width == 0 || raw.height == 0 {
            note_text_diag(acc, "text.layer_base: text.layer_size_unknown".to_string());
            continue;
        }
        let dims = (raw.width, raw.height);
        let signature = text_signature(&draws, layout, dims);
        let (cached_rev, cached_sig, cached_raw) = surfaces.text_state(&id);
        if cached_sig == signature && cached_rev == revision && cached_raw == raw.hash {
            if let Some(content) = surfaces.content(&id) {
                contents.insert(id, content.clone());
            }
            continue;
        }

        let base_key = surfaces.raw_identity(&id).unwrap_or(raw.hash);

        let has_image_glyph = draws.iter().any(|draw| draw.image.is_some());
        if let Some(gpu_text) = text_gpu.as_mut() {
            if !has_image_glyph && layout.is_none() && raw.is_identity() && !draws.is_empty() {
                let mut placements: Vec<crate::core::GlyphPlacement> = Vec::new();
                let mut collected = true;
                let mut gpu_glyphs = 0u32;
                let mut gpu_missing = 0usize;
                for draw in draws {
                    match text.collect_glyphs_skipping_missing(draw) {
                        Ok((mut items, missing)) => {
                            gpu_missing = gpu_missing.saturating_add(missing);
                            let passes = draw.composite_passes().max(1) as usize;
                            gpu_glyphs = gpu_glyphs.saturating_add((items.len() / passes) as u32);
                            placements.append(&mut items);
                        }
                        Err(reason) => {
                            if tuning.text_gpu_debug {
                                log::warn!(
                                    target: "yu-render",
                                    "[text-gpu] collect failed layer={} err={reason} \
                                     bytes={} set={:?} bno={:?} font_no={:?}",
                                    id.display(),
                                    String::from_utf8_lossy(&draw.bytes),
                                    draw.set,
                                    draw.bno,
                                    draw.style.font_no
                                );
                            }
                            collected = false;
                            break;
                        }
                    }
                }
                if gpu_missing > 0 {
                    merge_text_stats(
                        acc,
                        crate::core::TextPaintStats {
                            missing: gpu_missing,
                            ..crate::core::TextPaintStats::default()
                        },
                    );
                }
                if collected && !placements.is_empty() {
                    let identity = text_gpu_identity(revision, signature, raw.hash, base_key);
                    if let Some(target) = gpu_text.cached(&id, identity) {
                        merge_text_stats(
                            acc,
                            crate::core::TextPaintStats {
                                draws: draws.len(),
                                glyphs: gpu_glyphs as usize,
                                ..crate::core::TextPaintStats::default()
                            },
                        );
                        gpu_stats.cached += 1;
                        let content = finish_content(
                            surfaces,
                            target,
                            dims.0,
                            dims.1,
                            raw.display,
                            Some(raw.bilinear),
                        );
                        surfaces.set_text_content(&id, content.clone(), raw.clone());
                        surfaces.note_text_baked(&id, revision, signature, raw.hash);
                        contents.insert(id.clone(), content);
                        continue;
                    }
                    match gpu_text.build(
                        ctx,
                        surfaces,
                        &id,
                        identity,
                        Rc::clone(&raw.tex),
                        &placements,
                    ) {
                        Ok((target, jobs)) => {
                            merge_text_stats(
                                acc,
                                crate::core::TextPaintStats {
                                    draws: draws.len(),
                                    glyphs: gpu_glyphs as usize,
                                    ..crate::core::TextPaintStats::default()
                                },
                            );
                            gpu_stats.layers += 1;
                            for job in jobs {
                                gpu_stats.glyphs += u64::from(job.glyphs);
                                gpu_stats.draws += u64::from(job.draw_count);
                                text_jobs.push(job);
                            }
                            let content = finish_content(
                                surfaces,
                                target,
                                dims.0,
                                dims.1,
                                raw.display,
                                Some(raw.bilinear),
                            );
                            surfaces.set_text_content(&id, content.clone(), raw.clone());
                            surfaces.note_text_baked(&id, revision, signature, raw.hash);
                            contents.insert(id.clone(), content);
                            continue;
                        }
                        Err(reason) => {
                            if tuning.text_gpu_debug {
                                log::warn!(
                                    target: "yu-render",
                                    "[text-gpu] fallback layer={} reason={reason} \
                                     draws={} glyphs={} raw={}x{}",
                                    id.display(),
                                    draws.len(),
                                    gpu_glyphs,
                                    raw.width,
                                    raw.height
                                );
                            }
                            gpu_stats.fallback += 1;
                        }
                    }
                } else {
                    if tuning.text_gpu_debug {
                        let why = if has_image_glyph {
                            "image_glyph"
                        } else if layout.is_some() {
                            "layout"
                        } else if !raw.is_identity() {
                            "raw_not_identity"
                        } else if draws.is_empty() {
                            "no_draws"
                        } else if !collected {
                            "collect_failed"
                        } else {
                            "no_placements"
                        };
                        log::warn!(
                            target: "yu-render",
                            "[text-gpu] skip layer={} reason={why} \
                             draws={} glyphs={} raw={}x{}",
                            id.display(),
                            draws.len(),
                            gpu_glyphs,
                            raw.width,
                            raw.height
                        );
                    }
                    gpu_stats.fallback += 1;
                }
            }
        }
        let cpu_started = std::time::Instant::now();
        let cpu_base: Result<Rc<Texture>, String> = if let Some(hit) =
            text.cached_base(&id, base_key)
        {
            Ok(hit)
        } else if let Some(asset) =
            asset_identity_base(ctx, layers, textures, gpu, targets, bases, &id, &raw)
        {
            text.store_base(&id, base_key, Rc::clone(&asset));
            Ok(asset)
        } else {
            match content_cpu(ctx, layers, textures, contents, &id, &raw) {
                Ok((texture, info)) => {
                    if info.readbacks > 0 {
                        log::debug!(
                            target: "yu-render",
                            "[text-base] layer={} raw={}x{} base_key={:#x} raw_hash={:#x} readback={}us",
                            id.display(),
                            raw.width,
                            raw.height,
                            base_key,
                            raw.hash,
                            info.readback_us
                        );
                    }
                    cpu_info.readback_us = cpu_info.readback_us.saturating_add(info.readback_us);
                    cpu_info.readbacks = cpu_info.readbacks.saturating_add(info.readbacks);
                    cpu_info.asset_us = cpu_info.asset_us.saturating_add(info.asset_us);
                    cpu_info.asset_bytes = cpu_info.asset_bytes.saturating_add(info.asset_bytes);
                    let texture = Rc::new(texture);
                    text.store_base(&id, base_key, Rc::clone(&texture));
                    Ok(texture)
                }
                Err(reason) => Err(reason),
            }
        };
        cpu_base_us = cpu_base_us
            .saturating_add(u64::try_from(cpu_started.elapsed().as_micros()).unwrap_or(u64::MAX));
        let images = text_images_for_draws(textures, &draws);

        let image_missing = draws.iter().any(|draw| {
            draw.image
                .as_ref()
                .is_some_and(|image| !images.contains_key(&image.asset))
        });
        let image_draws = draws.iter().filter(|draw| draw.image.is_some()).count();
        if image_draws > 0 {
            log::debug!(
                target: "yu-render",
                "[text-image] layer={} draws={} image_draws={} assets={}",
                id.display(),
                draws.len(),
                image_draws,
                images.len()
            );
        }
        let composed = text.compose_layer_cached_assets(
            &id,
            revision,
            raw.hash,
            dims,
            &draws,
            layout,
            &images,
            || cpu_base,
        );
        let (composed, stats) = match composed {
            Ok(value) => value,
            Err(reason) => {
                note_text_diag(acc, format!("text.layer_base: {reason}"));
                continue;
            }
        };
        if image_draws > 0 {
            log::debug!(
                target: "yu-render",
                "[text-image] composed={} draws={} glyphs={} missing={} diags={:?}",
                composed.is_some(),
                stats.draws,
                stats.glyphs,
                stats.missing,
                stats.diags
            );
        }
        merge_text_stats(acc, stats);
        let Some(composed) = composed else {
            if !image_missing {
                surfaces.note_text_baked(&id, revision, signature, raw.hash);
            }
            continue;
        };

        let existing = text_uploads
            .layers
            .get(&id)
            .map(|(hash, tex)| (*hash, Rc::clone(tex)));
        let old_upload = existing.as_ref().map(|(_, tex)| tex.id);

        let (tex, cache_hash): (Rc<TexRef>, Option<u64>) = match existing {
            Some((hash, tex))
                if hash == composed.hash
                    && tex.width == composed.texture.width
                    && tex.height == composed.texture.height =>
            {
                (tex, None)
            }
            Some((hash, tex))
                if composed.dirty.is_some()
                    && !targets.holds_snapshot_texture(tex.id)
                    && composed.prev_hash == Some(hash)
                    && tex.width == composed.texture.width
                    && tex.height == composed.texture.height =>
            {
                let rect = composed.dirty.expect("dirty checked above");
                let stride = composed.texture.width as usize * 4;
                let offset = rect.y0 as usize * stride + rect.x0 as usize * 4;
                let width = rect.x1 - rect.x0;
                let height = rect.y1 - rect.y0;
                ctx.queue.write_texture(
                    wgpu::TexelCopyTextureInfo {
                        texture: &tex.texture,
                        mip_level: 0,
                        origin: wgpu::Origin3d {
                            x: rect.x0,
                            y: rect.y0,
                            z: 0,
                        },
                        aspect: wgpu::TextureAspect::All,
                    },
                    &composed.texture.rgba[offset..],
                    wgpu::TexelCopyBufferLayout {
                        offset: 0,
                        bytes_per_row: Some(stride as u32),
                        rows_per_image: Some(height),
                    },
                    wgpu::Extent3d {
                        width,
                        height,
                        depth_or_array_layers: 1,
                    },
                );
                (tex, Some(composed.hash))
            }
            _ => {
                let id_upload = match gpu.upload(
                    ctx,
                    composed.texture.width,
                    composed.texture.height,
                    &composed.texture.rgba,
                    "text layer",
                ) {
                    Ok(id) => id,
                    Err(diag) => {
                        note_text_diag(
                            acc,
                            format!("text.layer_base: {} {}", diag.code, diag.detail),
                        );
                        continue;
                    }
                };
                let uploaded = gpu.get(id_upload).expect("uploaded text texture exists");
                let tex = Rc::new(TexRef {
                    id: id_upload,
                    width: uploaded.width,
                    height: uploaded.height,
                    texture: uploaded.texture.clone(),
                    view: uploaded.view.clone(),
                });

                if let Some(old_id) = old_upload {
                    gpu.remove(old_id, pipelines);
                }
                (tex, Some(composed.hash))
            }
        };
        if let Some(hash) = cache_hash {
            text_uploads
                .layers
                .insert(id.clone(), (hash, Rc::clone(&tex)));
        }
        let content = finish_content(surfaces, tex, dims.0, dims.1, raw.display, None);
        surfaces.set_text_content(&id, content.clone(), raw.clone());
        if !image_missing {
            surfaces.note_text_baked(&id, revision, signature, raw.hash);
        }
        contents.insert(id, content);
    }
    (cpu_base_us, cpu_info, gpu_stats)
}
