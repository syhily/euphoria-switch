use super::*;
impl GfxState {
    pub(crate) fn snapshot_display_size(&self, id: CopyId) -> Option<SizeU32> {
        let mut current = id;
        let mut regions: Vec<CopyRegion> = Vec::new();
        for _ in 0..64 {
            let mut base = None;
            if let Some(surface) = self.frozen_surface(current) {
                base = Some(surface.size());
            } else if let Some(size) = self.snapshot_sizes.get(&current) {
                base = Some(*size);
            } else if let Some(file) = self.snapshot_files.get(&current) {
                if let Some(size) = self.asset_sizes.get(file) {
                    let region = self
                        .snapshot_regions
                        .get(&current)
                        .copied()
                        .unwrap_or(CopyRegion::Full);
                    base = snapshot_region_display(*size, region).map(|(display, _)| display);
                }
            }
            if let Some(mut size) = base {
                for region in regions.iter().rev() {
                    size = snapshot_region_display(size, *region)?.0;
                }
                return Some(size);
            }
            let source = self.snapshot_sources.get(&current)?;
            regions.push(
                self.snapshot_regions
                    .get(&current)
                    .copied()
                    .unwrap_or(CopyRegion::Full),
            );
            current = *source;
        }
        None
    }

    #[must_use]
    pub fn snapshot_meta_len(&self) -> (usize, usize) {
        (self.snapshot_sizes.len(), self.snapshot_files.len())
    }

    pub fn trace_layer_size(&self, id: &LayerId, layer: &Layer) -> SizeU32 {
        if layer.is_group() {
            return self.set_canvas_size(id, layer);
        }
        if let (Ok(width), Ok(height)) = (
            self.query_layer_size(layer, true),
            self.query_layer_size(layer, false),
        ) {
            if width > 0 || height > 0 {
                return SizeU32 {
                    width: u32::try_from(width).unwrap_or(0),
                    height: u32::try_from(height).unwrap_or(0),
                };
            }
        }
        match &layer.texture {
            TextureRef::Asset(key) => self
                .resident_assets
                .freeze(key)
                .map(|asset| crate::FrozenSurface::Asset(asset).size()),
            _ => None,
        }
        .or_else(|| layer.image_size())
        .unwrap_or(SizeU32 {
            width: 1,
            height: 1,
        })
    }

    pub fn trace_snapshot(&self) -> String {
        let mut out = String::from("{\"kind\":\"gfx_snapshot\",\"layers\":[");
        self.trace_layers_into(&mut out);
        out.push_str("]}");
        out
    }

    pub(crate) fn trace_layers_into(&self, out: &mut String) {
        let mut ids: Vec<&LayerId> = self.nodes.keys().collect();
        ids.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        for (i, id) in ids.iter().enumerate() {
            if i > 0 {
                out.push(',');
            }
            self.trace_row_into(id, out);
        }
    }

    pub fn trace_state_snapshot(&self) -> String {
        use std::fmt::Write as _;
        let style = &self.style;
        let color2 = style.color2.map_or(-1, |c| i64::from(c as i32));
        let mut out = String::from("{\"layers\":[");
        self.trace_layers_into(&mut out);
        let _ = write!(
            out,
            "],\"text\":{{\"size_x\":{},\"size_y\":{},\"color\":{},\"color2\":{},\"bold\":{},\"antialias\":{},\"draw_mode\":{},\"gradation\":{},\"rotation\":{}}},",
            style.size_x,
            style.size_y,
            style.color,
            color2,
            u8::from(style.bold),
            u8::from(style.antialias),
            style.draw_mode,
            style.gradation,
            style.rotation,
        );
        out.push_str("\"buffers\":{");
        let mut ids: Vec<&LayerId> = self.nodes.keys().collect();
        ids.sort_by(|a, b| a.as_bytes().cmp(b.as_bytes()));
        let mut first = true;
        for id in ids {
            let layer = &self.nodes[id].layer;
            let summary = if layer.is_group() {
                None
            } else {
                self.layer_surface(id).map(|surface| {
                    let texture = surface.to_texture();
                    (
                        texture.width,
                        texture.height,
                        buffer_sha256_hex(&texture.rgba),
                    )
                })
            };
            if let Some((width, height, hash)) = summary {
                if !first {
                    out.push(',');
                }
                first = false;
                yu_model::json::push_json_bytes(&mut out, id.as_bytes());
                let _ = write!(out, ":{{\"w\":{width},\"h\":{height},\"hash\":\"{hash}\"}}");
            }
        }
        out.push_str("}}");
        out
    }

    pub fn trace_command_rows(
        &mut self,
        name: &str,
        args: &[ArgValue],
        direct: Option<(&[u8], Option<i64>)>,
    ) -> String {
        let (table, count) = match name {
            "CG" => (&self.cg_names, 1usize),
            "CGACT" => (&self.cgact_names, 4),
            "CGEND" => (&self.cgend_names, 1),
            _ => return String::from("null"),
        };
        let mut ids: [Option<&[u8]>; 4] = [None; 4];
        let mut idnos: [Option<i64>; 4] = [None; 4];
        let mut any = false;
        for a in args {
            let key = self.keyword_name(table, a.slot);
            if table.is_empty() && usize::from(a.slot) < count {
                if let Value::Str(b) = &a.value {
                    ids[usize::from(a.slot)] = Some(b.as_slice());
                    any = true;
                }
                continue;
            }
            let Some(key) = key else {
                continue;
            };
            let index = match key.as_ref() {
                "ID" => 0,
                "ID2" => 1,
                "ID3" => 2,
                "ID4" => 3,
                "IDNO" | "IDNO2" | "IDNO3" | "IDNO4" => {
                    let i = match key.as_ref() {
                        "IDNO" => 0,
                        "IDNO2" => 1,
                        "IDNO3" => 2,
                        _ => 3,
                    };
                    if let Value::Int(n) = &a.value {
                        idnos[i] = Some(*n);
                    }
                    continue;
                }
                _ => continue,
            };
            if index < count {
                if let Value::Str(b) = &a.value {
                    ids[index] = Some(b.as_slice());
                    any = true;
                }
            }
        }
        if let Some((id, idno)) = direct {
            ids[0] = Some(id);
            idnos[0] = idno;
            any = true;
        }
        if !any {
            return String::from("null");
        }
        let last = (0..count).rev().find(|&i| ids[i].is_some()).unwrap_or(0);
        let mut out = String::from("[");
        for i in 0..=last {
            if i > 0 {
                out.push(',');
            }
            match ids[i] {
                Some(id) => {
                    let path = self
                        .path_interner
                        .normalize(id, idnos[i], id.ends_with(b"/"))
                        .path;
                    match self.nodes.get(&path) {
                        Some(_) => self.trace_row_into(&path, &mut out),
                        None => out.push_str("null"),
                    }
                }
                None => out.push_str("null"),
            }
        }
        out.push(']');
        out
    }

    pub(crate) fn nodes_contains(&self, id: &LayerId) -> bool {
        self.nodes.contains_key(id)
    }

    pub(crate) fn trace_row_public(&self, id: &LayerId, out: &mut String) {
        self.trace_row_into(id, out);
    }

    pub(crate) fn trace_row_into(&self, id: &LayerId, out: &mut String) {
        use std::fmt::Write as _;
        let layer = &self.nodes[id].layer;
        let size = self.trace_layer_size(id, layer);
        let alpha_aware = self.layer_pixel_alpha(layer);
        let mut texture: Vec<u8> = Vec::new();
        match &layer.texture {
            TextureRef::Asset(name) => {
                texture.extend_from_slice(b"asset:");
                texture.extend_from_slice(name);
            }
            TextureRef::SolidBlack1x1 => texture.extend_from_slice(b"black"),
            TextureRef::Offscreen(owner) => {
                texture.extend_from_slice(format!("offscreen:{}", owner.display()).as_bytes());
            }
            TextureRef::Snapshot(_) => texture.extend_from_slice(b"snapshot"),
            TextureRef::Movie { asset, frame } => {
                texture.extend_from_slice(b"movie:");
                texture.extend_from_slice(asset);
                texture.extend_from_slice(format!("@{frame}").as_bytes());
            }
            TextureRef::None => texture.extend_from_slice(b"none"),
        }
        out.push('[');
        yu_model::json::push_json_bytes(out, id.as_bytes());
        out.push_str(",\"");
        out.push_str(match layer.kind {
            LayerKind::Image { .. } => "image",
            LayerKind::Group { .. } => "group",
        });
        out.push_str("\",");
        let _ = write!(
            out,
            "{},{},{},{},{},{},{},{},{},{},",
            layer.z,
            layer.alpha,
            layer.pending_alpha,
            u8::from(layer.visible),
            u8::from(layer.pending_visible),
            layer.blend as u8,
            layer.transform.x,
            layer.transform.y,
            size.width,
            size.height,
        );
        yu_model::json::push_json_bytes(out, &texture);
        write!(out, ",{},", u8::from(alpha_aware)).ok();
        match layer.mask.as_ref() {
            None => out.push_str("null"),
            Some(m) => yu_model::json::push_json_bytes(out, m.as_bytes()),
        }
        out.push(']');
    }

    #[cfg(feature = "capture-probe")]
    pub fn watch_screen_copy(&self, dest: LayerId) {
        self.screen_probe.replace(Some((dest, None)));
    }

    #[cfg(feature = "capture-probe")]
    pub fn take_screen_copy(&self) -> Option<crate::FrozenSurface> {
        self.screen_probe.take()?.1
    }

    pub fn screen_snapshot_requests(&self) -> u64 {
        self.screen_snapshot_requests
    }

    #[must_use]
    pub fn screen_contract_key_builds(&self) -> u64 {
        self.screen_contract_key_builds.get()
    }

    #[must_use]
    pub fn screen_contract_key_cache_hits(&self) -> u64 {
        self.screen_contract_key_cache_hits.get()
    }

    pub fn capture_screen_snapshot(
        &mut self,
    ) -> Option<std::sync::Arc<crate::frame::ScreenSnapshot>> {
        self.screen_snapshot_requests += 1;
        let mut passes = Vec::new();
        let mut emitted_groups = rustc_hash::FxHashSet::default();
        let produced = self.surface_producers();
        let mut probe = ProbeCache::default();
        self.build_group_passes(&mut passes, &mut emitted_groups, &produced, &mut probe);
        let mut screen_ops = Vec::new();
        if self.windows.get(&0).is_none_or(|w| w.visible) {
            let main = self
                .windows
                .get(&0)
                .and_then(|w| w.layer_set.as_ref())
                .unwrap_or(&self.config.main_layer_set);
            if self.nodes.get(main).is_some_and(|n| n.layer.is_group()) {
                self.emit_children_ops(
                    main,
                    &mut screen_ops,
                    &emitted_groups,
                    &produced,
                    &mut probe,
                );
            } else {
                self.emit_node_ops(
                    main,
                    &mut screen_ops,
                    &emitted_groups,
                    &produced,
                    &mut probe,
                );
            }
        }
        passes.push(Pass {
            target: PassTarget::Screen,
            ops: screen_ops,
            clear: Some(self.config.clear),
        });

        let text_draws = self.text_draws_now();
        let text_revisions = self.text_revisions_now();
        let text_layout = self.text_layout_now();
        let contract_key = self.cached_screen_contract_key();
        if self.last_screen_key.get() == Some(contract_key) {
            return None;
        }
        if let Some((cached_key, cached)) = &self.last_screen_capture {
            if *cached_key == contract_key {
                return Some(std::sync::Arc::clone(cached));
            }
        }
        let layers = self.nodes.values().map(|n| Arc::clone(&n.layer)).collect();

        let mut snapshot_textures = BTreeSet::new();
        let mut add = |texture: &TextureRef| {
            if let TextureRef::Snapshot(id) = texture {
                snapshot_textures.insert(*id);
            }
        };
        for pass in &passes {
            for op in &pass.ops {
                match op {
                    Op::Layer(layer) => add(&layer.texture),
                    Op::Group(group) => add(&group.layer.texture),
                    Op::Transition(t) => {
                        add(&t.from);
                        if let Some(to) = &t.to {
                            add(to);
                        }
                    }
                    Op::Mask(mask) => add(&mask.layer.texture),
                    Op::Copy(_) | Op::Image(_) => {}
                }
            }
        }

        let mut layer_ids: BTreeSet<LayerId> = BTreeSet::new();
        for pass in &passes {
            if let PassTarget::Offscreen(id) = &pass.target {
                layer_ids.insert(id.clone());
            }
            for op in &pass.ops {
                Self::for_each_op_layer(op, |id| {
                    layer_ids.insert(id.clone());
                });
            }
        }
        for draw in text_draws.iter() {
            layer_ids.insert(draw.target.clone());
        }
        if let Some(target) = text_layout.as_ref().and_then(|l| l.target.clone()) {
            layer_ids.insert(target);
        }
        Some(std::sync::Arc::new(crate::frame::ScreenSnapshot {
            layers,
            passes,
            text_draws,
            text_revisions,
            text_layout,
            snapshot_textures,
            layer_ids,
            contract_key,
            frame: self.frame,
        }))
    }

    pub(crate) fn cached_screen_contract_key(&self) -> u64 {
        let epoch = self.screen_contract_epoch.get();
        if let Some((cached_epoch, key)) = *self.screen_contract_cache.borrow() {
            if cached_epoch == epoch {
                self.screen_contract_key_cache_hits
                    .set(self.screen_contract_key_cache_hits.get() + 1);
                return key;
            }
        }
        self.screen_contract_key_builds
            .set(self.screen_contract_key_builds.get() + 1);
        let key = epoch;
        self.screen_contract_cache.replace(Some((epoch, key)));
        key
    }

    pub(crate) fn snapshot_texture_ids(&self) -> BTreeSet<CopyId> {
        self.screen_snapshots
            .values()
            .filter(|snap| snap.frame.saturating_add(1) >= self.frame)
            .flat_map(|snap| snap.snapshot_textures.iter().copied())
            .collect()
    }

    pub(crate) fn push_copy_log(&mut self, op: CopyOp) {
        if self.copy_log.len() >= MAX_OP_LOG {
            let drop = self.copy_log.len() / 2;
            self.copy_log.drain(..drop);
            self.copy_log_dropped += drop as u64;
            self.rebuild_log_indices();
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::LOG_TRUNCATED,
                    format!("the copy log hit the {MAX_OP_LOG} cap; the oldest entry was dropped"),
                ),
            );
        }
        self.index_note_copy(&op);
        self.copy_log.push(op);
    }

    pub fn push_image_log(&mut self, op: ImageOp) {
        let whole_layer = region_covers_whole(
            op.target
                .as_ref()
                .or(Some(&op.source))
                .and_then(|id| self.nodes.get(id))
                .and_then(|n| n.layer.image_size()),
            op.x,
            op.y,
            op.x2,
            op.y2,
        );
        let flag_effect = paint_flag(&op.action, op.set.as_ref(), whole_layer);
        if let Some(value) = flag_effect {
            if let Some(node) = self.nodes.get_mut(op.target.as_ref().unwrap_or(&op.source)) {
                Arc::make_mut(&mut node.layer).alpha_aware = value;
            }
        }
        self.supersede_image_op(&op);
        self.supersede_full_paint(&op);
        if self.image_log.len() >= MAX_OP_LOG {
            let drop = self.image_log.len() / 2;
            self.image_log.drain(..drop);
            self.baked_images.borrow_mut().clear();
            self.image_log_dropped += drop as u64;
            self.rebuild_log_indices();
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::LOG_TRUNCATED,
                    format!("the image log hit the {MAX_OP_LOG} cap; the oldest entry was dropped"),
                ),
            );
        }
        self.index_note_image(&op);
        self.image_log.push(op);
    }

    pub(crate) fn index_note_copy(&mut self, op: &CopyOp) {
        if op.status == OpStatus::Executable {
            self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        *self.copy_dest_counts.entry(op.dest.clone()).or_insert(0) += 1;
    }

    pub(crate) fn index_note_image(&mut self, op: &ImageOp) {
        if op.status == OpStatus::Executable {
            self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        *self
            .image_source_counts
            .entry(op.source.clone())
            .or_insert(0) += 1;
        *self.image_target_counts.entry(target.clone()).or_insert(0) += 1;
        let tail = self.layer_tail.entry(target.clone()).or_default();
        if op.status != OpStatus::Executable || !op.action.is_meido() || target != &op.source {
            tail.last_non_meido_seq = op.seq;
        } else {
            tail.last_meido = Some((
                op.seq,
                op.set
                    .as_ref()
                    .and_then(EngineValue::as_int)
                    .map(|v| (v as u32) & 0x00ff_ffff),
            ));
        }
    }

    pub(crate) fn index_forget_copy(&mut self, op: &CopyOp) {
        if op.status == OpStatus::Executable {
            self.forget_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        decrement_layer_count(&mut self.copy_dest_counts, &op.dest);
    }

    pub(crate) fn index_forget_image(&mut self, op: &ImageOp) {
        if op.status == OpStatus::Executable {
            self.forget_snapshot_read(op.source_texture.as_ref(), op.seq);
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        decrement_layer_count(&mut self.image_target_counts, target);
        decrement_layer_count(&mut self.image_source_counts, &op.source);

        if let Some(tail) = self.layer_tail.get_mut(target) {
            if tail.last_meido.is_some_and(|(seq, _)| seq == op.seq) {
                tail.last_meido = None;
                tail.last_non_meido_seq = tail.last_non_meido_seq.max(op.seq);
            } else if op.action.is_meido() && target == &op.source {
                tail.last_non_meido_seq = tail.last_non_meido_seq.max(op.seq);
            }
        }
    }

    pub(crate) fn note_snapshot_read(&mut self, source_texture: Option<&TextureRef>, seq: u64) {
        let Some(TextureRef::Snapshot(id)) = source_texture else {
            return;
        };
        let seqs = self.snapshot_reads.entry(*id).or_default();

        match seqs.last_mut() {
            Some((last, count)) if *last == seq => *count += 1,
            Some((last, _)) if *last < seq => seqs.push((seq, 1)),
            Some(_) => {
                let index = seqs.partition_point(|(value, _)| *value < seq);
                match seqs.get_mut(index) {
                    Some((value, count)) if *value == seq => *count += 1,
                    _ => seqs.insert(index, (seq, 1)),
                }
            }
            None => seqs.push((seq, 1)),
        }
    }

    pub(crate) fn forget_snapshot_read(&mut self, source_texture: Option<&TextureRef>, seq: u64) {
        let Some(TextureRef::Snapshot(id)) = source_texture else {
            return;
        };
        let Some(seqs) = self.snapshot_reads.get_mut(id) else {
            return;
        };
        let index = seqs.partition_point(|(value, _)| *value < seq);
        let Some((value, count)) = seqs.get_mut(index) else {
            return;
        };
        if *value != seq {
            return;
        }
        *count -= 1;
        if *count == 0 {
            seqs.remove(index);
        }
        if seqs.is_empty() {
            self.snapshot_reads.remove(id);
        }
    }

    pub(crate) fn rebuild_log_indices(&mut self) {
        let image_log = std::mem::take(&mut self.image_log);
        let copy_log = std::mem::take(&mut self.copy_log);
        self.snapshot_reads.clear();
        self.image_target_counts.clear();
        self.copy_dest_counts.clear();
        self.layer_tail.clear();
        self.image_source_counts.clear();
        for op in &image_log {
            self.index_note_image(op);
        }
        for op in &copy_log {
            if op.status == OpStatus::Executable {
                self.note_snapshot_read(op.source_texture.as_ref(), op.seq);
            }
            *self.copy_dest_counts.entry(op.dest.clone()).or_insert(0) += 1;
        }
        self.image_log = image_log;
        self.copy_log = copy_log;
    }
}
