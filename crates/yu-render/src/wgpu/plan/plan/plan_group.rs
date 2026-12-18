use super::*;

pub(crate) fn plan_reads(frame: &CompositorFrame, targets: &TargetSet) -> PlanReads {
    if !targets.defer_enabled() {
        return PlanReads::default();
    }
    let mut reads = PlanReads {
        snapshots: BTreeSet::new(),
        layers: BTreeSet::new(),
    };
    for pass in &frame.passes {
        for op in &pass.ops {
            if op.status() != OpStatus::Executable {
                continue;
            }
            match op {
                Op::Layer(layer) => {
                    reads.layers.insert(layer.id.clone());
                    if let Some(mask) = &layer.mask {
                        reads.layers.insert(mask.clone());
                    }
                }
                Op::Group(group) => {
                    reads.layers.insert(group.layer.id.clone());
                    if let Some(mask) = &group.layer.mask {
                        reads.layers.insert(mask.clone());
                    }
                }
                Op::Transition(transition) => {
                    reads.layers.insert(transition.layer.id.clone());
                    if let Some(mask) = &transition.layer.mask {
                        reads.layers.insert(mask.clone());
                    }
                    for texture in std::iter::once(&transition.from)
                        .chain(transition.to.iter())
                        .chain(transition.to_base.iter())
                    {
                        if let TextureRef::Snapshot(id) = texture {
                            reads.snapshots.insert(*id);
                        }
                    }
                }
                Op::Mask(mask) => {
                    reads.layers.insert(mask.layer.id.clone());
                    reads.layers.insert(mask.mask.clone());
                }
                Op::Copy(copy) => {
                    if let CopySource::Layer(id) = &copy.source {
                        reads.layers.insert(id.clone());
                    }
                    if let Some(TextureRef::Snapshot(id)) = &copy.source_texture {
                        reads.snapshots.insert(*id);
                    }
                }
                Op::Image(image) => {
                    reads.layers.insert(image.source.clone());
                    if let Some(source2) = &image.source2 {
                        reads.layers.insert(source2.clone());
                    }
                    if let Some(source3) = &image.source3 {
                        reads.layers.insert(source3.clone());
                    }
                    if let Some(target) = &image.target {
                        reads.layers.insert(target.clone());
                    }
                    for texture in image
                        .source_texture
                        .iter()
                        .chain(image.target_base.iter().map(|base| &base.texture))
                    {
                        if let TextureRef::Snapshot(id) = texture {
                            reads.snapshots.insert(*id);
                        }
                    }
                }
            }
        }
    }
    for id in frame.text_revisions.keys() {
        reads.layers.insert(id.clone());
    }

    for (id, snapshot) in &frame.screen_snapshots {
        if !targets.has_snapshot(*id) {
            reads
                .snapshots
                .extend(snapshot.snapshot_textures.iter().copied());
        }
    }
    for layer in &frame.layers {
        if reads.layers.contains(&layer.id) {
            if let TextureRef::Snapshot(snapshot) = &layer.texture {
                reads.snapshots.insert(*snapshot);
            }
        }
    }
    reads
}

#[allow(clippy::too_many_arguments)]
pub(crate) fn plan(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    reads: &PlanReads,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    targets: &mut TargetSet,
    surfaces: &mut LayerSurfaces,
    text_uploads: &mut TextUploads,
    source_text_uploads: &mut TextUploads,

    backbuffer: Option<&Surface>,
    backbuffer_gpu: &mut Option<(u64, u64)>,
    screen_surface: Option<&TexRef>,
    text: &mut TextComposer,
    text_gpu: &mut Option<crate::wgpu::text_gpu::TextGpuRenderer>,
    force_bilinear_scale: bool,
    tuning: crate::core::RenderTuning,
) -> Result<(FramePlan, RenderReport, RenderPhases), Diag> {
    let started = std::time::Instant::now();
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut passes = Vec::new();
    let plan_layers: &[Arc<Layer>] = frame
        .active_layers
        .as_deref()
        .unwrap_or(frame.layers.as_slice());

    let live_ids: rustc_hash::FxHashSet<&LayerId> =
        frame.layers.iter().map(|layer| &layer.id).collect();
    {
        targets.prune_composites(&live_ids, pipelines);
        let mut live_offscreen: BTreeSet<LayerId> = frame
            .passes
            .iter()
            .filter_map(|pass| match &pass.target {
                PassTarget::Offscreen(id) => Some(id.clone()),
                _ => None,
            })
            .collect();
        for layer in &frame.layers {
            if let TextureRef::Offscreen(id) = &layer.texture {
                live_offscreen.insert(id.clone());
            }
        }
        targets.prune_offscreen(&live_offscreen, pipelines);
    }
    for id in source_text_uploads.retain_derived(&live_ids, SOURCE_TEXT_SUFFIX) {
        gpu.remove(id, pipelines);
    }
    for id in text_uploads.retain(&live_ids) {
        gpu.remove(id, pipelines);
    }
    let timing = tuning.render_timing;
    let trace_geometry = tuning.render_trace_geometry;

    let mut acc = Accum::new(frame);
    let mut aux: Vec<wgpu::BindGroup> = Vec::new();
    let mut views: BTreeMap<u64, wgpu::TextureView> = BTreeMap::new();
    let mut textures_map: BTreeMap<u64, wgpu::Texture> = BTreeMap::new();
    let mut keepalive: BTreeMap<u64, Rc<TexRef>> = BTreeMap::new();
    let mut bases: BTreeMap<(LayerId, u64), Rc<TexRef>> = BTreeMap::new();
    let mut contents: Contents = Contents::new();
    let mut chain_index: BTreeMap<LayerId, usize> = BTreeMap::new();
    let mut transition_bind_groups: Vec<wgpu::BindGroup> = Vec::new();
    let mut transition_buffers: Vec<wgpu::Buffer> = Vec::new();

    for layer in plan_layers {
        let token = base_token_of(frame, targets, &layer.id, Some(layer), None);
        if surfaces.sync_base(&layer.id, token) {
            contents.remove(&layer.id);
            continue;
        }
        if let Some(raw) = surfaces.raw_content(&layer.id) {
            contents.insert(layer.id.clone(), raw);
            contents.set_base(&layer.id, layer.texture.clone());
        } else if let Some(content) = surfaces.content(&layer.id) {
            contents.insert(layer.id.clone(), content.clone());
            contents.set_base(&layer.id, layer.texture.clone());
        }
    }

    let mut first_read: BTreeMap<LayerId, u64> = BTreeMap::new();
    {
        let mut chain_seqs: BTreeMap<LayerId, Vec<u64>> = BTreeMap::new();
        for pass in &frame.passes {
            let PassTarget::Texture(_) = &pass.target else {
                continue;
            };
            for op in &pass.ops {
                if op.status() != OpStatus::Executable {
                    continue;
                }
                match op {
                    Op::Image(image) => {
                        let dest = image.target.as_ref().unwrap_or(&image.source);
                        chain_seqs.entry(dest.clone()).or_default().push(image.seq);

                        if surfaces
                            .last_applied_seq(dest)
                            .is_some_and(|last| image.seq <= last)
                        {
                            continue;
                        }
                        if &image.source != dest {
                            first_read.entry(image.source.clone()).or_insert(image.seq);
                        }
                        if let Some(source2) = &image.source2 {
                            if source2 != dest {
                                first_read.entry(source2.clone()).or_insert(image.seq);
                            }
                        }
                    }
                    Op::Copy(copy) => {
                        if let CopySource::Layer(id) = &copy.source {
                            if id != &copy.dest {
                                first_read.entry(id.clone()).or_insert(copy.seq);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        for (layer, seqs) in chain_seqs {
            let applied = surfaces.applied_len(&layer);
            if applied == 0 {
                continue;
            }

            if let Some(&prefix) = frame.image_prefixes.get(&layer) {
                if seqs.first().is_some_and(|&seq| seq > prefix) {
                    if let Some((len, content)) = surfaces.prepare_image_suffix(&layer, prefix) {
                        contents.insert(layer.clone(), content);
                        chain_index.insert(layer, len);
                        continue;
                    }
                }
            }
            let mut common = 0usize;
            while common < applied
                && common < seqs.len()
                && surfaces.applied_at(&layer, common).map(|entry| entry.0) == Some(seqs[common])
            {
                common += 1;
            }
            if common < applied {
                surfaces.truncate_applied(&layer, 0);
                surfaces.clear_content(&layer);
                contents.remove(&layer);
            }
        }
    }
    let force_materialize: BTreeSet<LayerId> = first_read
        .into_iter()
        .filter(|(id, seq)| {
            surfaces
                .last_applied_seq(id)
                .is_some_and(|last| last >= *seq)
        })
        .map(|(id, _)| id)
        .collect();

    let layer_index: HashMap<&LayerId, &Layer> = plan_layers
        .iter()
        .map(|layer| (&layer.id, layer.as_ref()))
        .collect();

    if targets.defer_enabled() {
        let pending = targets.deferred_ids();
        let mut crops = BTreeMap::new();
        for id in pending {
            let needed = reads.snapshots.contains(&id)
                || targets
                    .deferred_snapshot(id)
                    .is_some_and(|snap| reads.layers.contains(&snap.dest));
            if !needed {
                continue;
            }
            let Some(snapshot) = targets.take_deferred(id) else {
                continue;
            };
            let mut writes = SurfaceWrites {
                passes: &mut passes,
                vertices: &mut vertices,
                aux: &mut aux,
                transition: &mut transition_bind_groups,
                transition_buffers: &mut transition_buffers,
                views: &mut views,
                textures: &mut textures_map,
                keepalive: &mut keepalive,
            };
            let key = snapshot.source.is_identity().then_some((
                snapshot.source.tex.id,
                snapshot.clip_x0,
                snapshot.clip_y0,
                snapshot.clip_w,
                snapshot.clip_h,
                snapshot.out_w,
                snapshot.out_h,
            ));
            let tex = if let Some(hit) = key.and_then(|key| crops.get(&key)) {
                surfaces.note_alias_hit();
                surfaces.stats_mut().snapshot_deduped += 1;
                Rc::clone(hit)
            } else {
                let tex =
                    materialize_snapshot_copy(ctx, pipelines, surfaces, &mut writes, &snapshot)
                        .map_err(|detail| {
                            Diag::fatal(code::TARGET, yu_diag::Boundary::Platform).with_detail(
                                format!(
                                    "deferred snapshot {} failed to materialize: {detail}",
                                    id.0
                                ),
                            )
                        })?;
                if let Some(key) = key {
                    crops.insert(key, Rc::clone(&tex));
                }
                tex
            };
            let content = snapshot_content(id, tex.clone());

            let dest_uses_snapshot = layer_index.get(&snapshot.dest).is_some_and(
                |layer| matches!(&layer.texture, TextureRef::Snapshot(sid) if *sid == id),
            );
            targets.set_snapshot(id, tex);
            if dest_uses_snapshot {
                surfaces.set_content(&snapshot.dest, content.clone());
                contents.insert(snapshot.dest.clone(), content);
            }
        }
    }

    let dead_writes = dead_full_writes(frame);

    let mut snapshot_dedup: BTreeMap<SnapshotDedupKey, Rc<TexRef>> = BTreeMap::new();
    let mut merge_patches = MergePatches::for_frame(frame);

    let mut image_ops = 0;
    let mut copy_ops = 0;
    let mut copy_time = std::time::Duration::ZERO;
    let mark_ops = started.elapsed();
    for pass in &frame.passes {
        let PassTarget::Texture(pass_target) = &pass.target else {
            continue;
        };
        acc.passes += 1;
        for op in &pass.ops {
            if pass_trace() {
                match op {
                    Op::Image(i) => eprintln!(
                        "[texop] f={} seq={} IMG {} -> {} {:?}",
                        frame.frame,
                        i.seq,
                        i.source.display(),
                        i.target
                            .as_ref()
                            .map(|t| t.display())
                            .unwrap_or_else(|| i.source.display()),
                        i.action,
                    ),
                    Op::Copy(c) => eprintln!(
                        "[texop] f={} seq={} COPY {:?} -> {}",
                        frame.frame,
                        c.seq,
                        c.source,
                        c.dest.display(),
                    ),
                    _ => {}
                }
            }
            match op {
                Op::Image(image) if op.status() == OpStatus::Executable => {
                    acc.ops_total += 1;
                    let mut writes = SurfaceWrites {
                        passes: &mut passes,
                        vertices: &mut vertices,
                        aux: &mut aux,
                        transition: &mut transition_bind_groups,
                        transition_buffers: &mut transition_buffers,
                        views: &mut views,
                        textures: &mut textures_map,
                        keepalive: &mut keepalive,
                    };
                    image_ops += 1;
                    let result = apply_image(
                        ctx,
                        frame,
                        &layer_index,
                        textures,
                        gpu,
                        pipelines,
                        targets,
                        surfaces,
                        &mut contents,
                        &mut bases,
                        text,
                        source_text_uploads,
                        &mut acc,
                        &mut writes,
                        &mut merge_patches,
                        &mut chain_index,
                        pass_target,
                        force_materialize.contains(pass_target),
                        image,
                        &dead_writes,
                        force_bilinear_scale,
                        tuning,
                    );
                    match result {
                        Ok(()) => acc.ops_drawn += 1,
                        Err(reason) => acc.skip(op, reason),
                    }
                }
                Op::Copy(copy) if op.status() == OpStatus::Executable => {
                    acc.ops_total += 1;
                    let mut writes = SurfaceWrites {
                        passes: &mut passes,
                        vertices: &mut vertices,
                        aux: &mut aux,
                        transition: &mut transition_bind_groups,
                        transition_buffers: &mut transition_buffers,
                        views: &mut views,
                        textures: &mut textures_map,
                        keepalive: &mut keepalive,
                    };
                    copy_ops += 1;
                    let copy_start = timing.then(std::time::Instant::now);
                    let result = apply_copy(
                        ctx,
                        frame,
                        &layer_index,
                        textures,
                        gpu,
                        pipelines,
                        targets,
                        surfaces,
                        &mut contents,
                        &mut bases,
                        &mut writes,
                        backbuffer,
                        backbuffer_gpu,
                        screen_surface,
                        text,
                        &mut acc,
                        pass_target,
                        copy,
                        reads,
                        &mut snapshot_dedup,
                        tuning,
                    );
                    if let Some(start) = copy_start {
                        copy_time += start.elapsed();
                    }
                    match result {
                        Ok(()) => acc.ops_drawn += 1,
                        Err(reason) => acc.skip(op, reason),
                    }
                }
                _ => {
                    acc.ops_total += 1;
                    let reason = match op.status() {
                        OpStatus::Unimplemented(why) => why.to_string(),
                        OpStatus::Executable => "texture_pass.not_executed".to_string(),
                    };
                    acc.skip(op, reason);
                }
            }
        }
    }
    let t_ops = started.elapsed() - mark_ops;

    let mark_text = started.elapsed();
    text.begin_frame_stats();
    if let Some(gpu_text) = text_gpu.as_mut() {
        gpu_text.begin_frame();
    }
    let mut text_jobs: Vec<crate::wgpu::text_gpu::TextGpuJob> = Vec::new();
    let (text_cpu_base_us, text_cpu_info, text_gpu_stats) = apply_text(
        ctx,
        frame,
        &layer_index,
        textures,
        gpu,
        pipelines,
        surfaces,
        &mut contents,
        &mut bases,
        text_uploads,
        text,
        &mut acc,
        targets,
        text_gpu,
        &mut text_jobs,
        tuning,
    );
    let text_stats = text.take_frame_stats();

    let mark_text_done = started.elapsed();

    for pass in &frame.passes {
        let PassTarget::Offscreen(id) = &pass.target else {
            continue;
        };
        acc.passes += 1;
        let (width, height) = group_surface_size(frame, id);
        if width == 0 || height == 0 {
            for op in &pass.ops {
                acc.ops_total += 1;
                acc.skip(op, "group.size.zero");
            }
            continue;
        }
        targets.ensure_offscreen(ctx, id, width, height, pipelines)?;
        let mut planned = PlannedPass {
            target: Some(PlannedTarget::Offscreen(id.clone())),
            clear: clear_color(pass.clear.unwrap_or(Clear::explicit([0, 0, 0, 0]))),
            first_vertex: vertices.len() as u32,
            ..PlannedPass::default()
        };
        {
            let mut planner = Planner {
                ctx,
                frame,
                layers: &layer_index,
                textures,
                gpu,
                pipelines,
                targets,
                vertices: &mut vertices,
                acc: &mut acc,
                contents: &contents,
                bases: &mut bases,
                views: &views,
                transition_bind_groups: &mut transition_bind_groups,
                transition_buffers: &mut transition_buffers,
                dst_width: width,
                dst_height: height,
                counted: true,
                trace_geometry,
            };
            for op in &pass.ops {
                planner.plan_op(op, &mut planned)?;
            }
        }
        passes.push(planned);
        acc.offscreen_passes += 1;
    }

    let mut screen_planned = false;
    for pass in &frame.passes {
        if !matches!(pass.target, PassTarget::Screen) {
            continue;
        }
        acc.passes += 1;
        let (width, height) = (frame.viewport.width, frame.viewport.height);
        targets.ensure_screen(ctx, width, height, pipelines)?;
        if let Some(screen) = targets.screen() {
            views.insert(screen.id, screen.view.clone());
        }
        let mut planned = PlannedPass {
            target: Some(PlannedTarget::Screen),
            clear: clear_color(frame.clear),
            first_vertex: vertices.len() as u32,
            ..PlannedPass::default()
        };
        {
            let mut planner = Planner {
                ctx,
                frame,
                layers: &layer_index,
                textures,
                gpu,
                pipelines,
                targets,
                vertices: &mut vertices,
                acc: &mut acc,
                contents: &contents,
                bases: &mut bases,
                views: &views,
                transition_bind_groups: &mut transition_bind_groups,
                transition_buffers: &mut transition_buffers,
                dst_width: width,
                dst_height: height,
                counted: true,
                trace_geometry,
            };
            for op in &pass.ops {
                planner.plan_op(op, &mut planned)?;
            }
        }
        passes.push(planned);
        screen_planned = true;
    }
    if !screen_planned {
        let (width, height) = (frame.viewport.width, frame.viewport.height);
        targets.ensure_screen(ctx, width, height, pipelines)?;
        passes.push(PlannedPass {
            target: Some(PlannedTarget::Screen),
            clear: clear_color(frame.clear),
            first_vertex: vertices.len() as u32,
            ..PlannedPass::default()
        });
    }

    let t_text = mark_text_done - mark_text;

    surfaces.retain_failed_image_prefixes(&acc.failed_targets);
    drop(merge_patches);
    surfaces.end_frame(&live_ids);

    drop(keepalive);

    let missing_assets = textures.issues();
    let total = started.elapsed();
    let stats = surfaces.stats();
    let phases = RenderPhases {
        plan_us: total.as_micros() as u64,
        image_us: t_ops.as_micros() as u64,
        image_ops,
        copy_ops,
        apply_copy_us: timing.then_some(copy_time.as_micros() as u64),
        text_us: t_text.as_micros() as u64,
        snap_us: 0,
        copy_text_us: 0,
        rest_us: total
            .as_micros()
            .saturating_sub(t_ops.as_micros() + t_text.as_micros()) as u64,
        text_bake_us: (text_stats.bake_ms * 1e3) as u64,
        text_hash_us: (text_stats.hash_ms * 1e3) as u64,
        text_paint_us: (text_stats.paint_ms * 1e3) as u64,
        text_base_us: (text_stats.base_ms * 1e3) as u64,
        text_cpu_base_us,
        text_cpu_readback_us: text_cpu_info.readback_us,
        text_cpu_readbacks: text_cpu_info.readbacks,
        text_cpu_asset_us: text_cpu_info.asset_us,
        text_cpu_asset_bytes: text_cpu_info.asset_bytes,
        text_cpu_cached: u64::from(text_stats.base_cache_hits),
        text_cpu_stores: u64::from(text_stats.base_cache_stores),
        text_gpu_layers: text_gpu_stats.layers,
        text_gpu_glyphs: text_gpu_stats.glyphs,
        text_gpu_draws: text_gpu_stats.draws,
        text_gpu_cached: text_gpu_stats.cached,
        text_gpu_fallback: text_gpu_stats.fallback,
        decode_us: textures.decode_stats().0,
        decode_bytes: textures.decode_stats().1,
        surface_passes: stats.surface_passes,
        blits: stats.blits,
        alias_hits: stats.alias_hits,
        reused_layers: stats.reused_layers,
        materialized: stats.materialized,
        cpu_fallbacks: stats.cpu_fallbacks,
        ..RenderPhases::default()
    };
    if timing {
        log::trace!(
            target: "yu-render",
            "[rt] frame={} plan={:.2}ms ops={:.2}ms text={:.2}ms layers={} passes={} ops={}/{} surfaces={} bytes={}MB",
            frame.frame,
            total.as_secs_f64() * 1e3,
            t_ops.as_secs_f64() * 1e3,
            t_text.as_secs_f64() * 1e3,
            frame.layers.len(),
            acc.passes,
            acc.ops_drawn,
            acc.ops_total,
            stats.live_surfaces,
            stats.live_bytes / (1024 * 1024),
        );
    }

    if pass_trace() {
        for (i, p) in passes.iter().enumerate() {
            let tgt = match &p.target {
                Some(PlannedTarget::Screen) => {
                    let id = targets.screen().map(|t| t.id).unwrap_or(0);
                    format!("SCREEN({id})")
                }
                Some(PlannedTarget::Offscreen(id)) => {
                    let tex = targets.offscreen(id).map(|t| t.id).unwrap_or(0);
                    format!("OFF:{}#{tex}", id.display())
                }
                Some(PlannedTarget::Surface(id)) => format!("SURF:{id}"),
                Some(PlannedTarget::Commands) => "CMDS".to_string(),
                None => "NONE".to_string(),
            };
            let draws: Vec<String> = p
                .draws
                .iter()
                .take(16)
                .map(|d| {
                    let sz = gpu
                        .get(d.texture_id)
                        .map(|t| format!("{}x{}", t.width, t.height))
                        .unwrap_or_else(|| "?".to_string());
                    format!("{:?}/tex={}({})/b={:?}", d.kind, d.texture_id, sz, d.blend)
                })
                .collect();
            eprintln!(
                "[pass] f={} i={} tgt={} clear=({:.2},{:.2},{:.2},{:.2}) draws={} [{}] blits={} clrT={} clrC={} load={}",
                frame.frame,
                i,
                tgt,
                p.clear.r,
                p.clear.g,
                p.clear.b,
                p.clear.a,
                p.draws.len(),
                draws.join(","),
                p.blits.len(),
                p.clear_targets.len(),
                p.clear_colors.len(),
                p.load,
            );
        }
    }
    Ok((
        FramePlan {
            passes,
            vertices,
            transition_bind_groups,
            transition_buffers,
            aux_bind_groups: aux,
            views,
            textures: textures_map,
            text_jobs,
        },
        acc.finish(missing_assets),
        phases,
    ))
}
