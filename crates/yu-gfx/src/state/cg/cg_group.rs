use super::*;
impl GfxState {
    pub(crate) fn apply_cg(&mut self, args: &[ArgValue]) {
        let probe = self.config.cg_timing;
        if !probe {
            return self.apply_cg_inner(args);
        }
        let t0 = std::time::Instant::now();
        self.apply_cg_inner(args);
        let after = (self.copy_log.len(), self.image_log.len(), self.nodes.len());
        let us = t0.elapsed().as_micros();

        if us >= 200 {
            self.push_diag(
                "CG",
                error::verbose(
                    error::code::PERF,
                    format!(
                        "[cg] slow cmd copy_log={} image_log={} nodes={}",
                        after.0, after.1, after.2
                    ),
                ),
            );
        }
    }

    pub fn apply_cg_parts(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        args: &[ArgValue],
        frame: u64,
        script: Option<u32>,
        pc: Option<u32>,
    ) {
        self.frame = frame;
        match self.try_apply_cg_fast(id, idno, args) {
            FastCg::NoOp => return,
            FastCg::Changed => {
                self.invalidate_frame();
                return;
            }
            FastCg::Miss => {}
        }
        self.invalidate_frame();
        self.cur_call = script.zip(pc);
        self.cur_call_cmd.clear();
        self.cur_call_cmd.push_str("CG");
        let mut params: smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]> =
            smallvec::SmallVec::new();
        let mut compound: smallvec::SmallVec<[(std::rc::Rc<str>, u8); 8]> =
            smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.cg_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CG", a.slot);
                continue;
            };
            if a.compound > 2 {
                compound.push((name.clone(), a.compound));
            }
            params.push((name, EngineValue::from_value(&a.value), a.offset));
        }
        self.apply_cg_resolved_with_compound(id, idno, &params, &compound);
        self.cur_call = None;
    }

    pub(crate) fn try_apply_cg_fast(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        args: &[ArgValue],
    ) -> FastCg {
        if cg_file_trace() || args.iter().any(|arg| arg.compound > 2) {
            return FastCg::Miss;
        }
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        let is_dir = path::normalize_into(id, idno, id.ends_with(b"/"), &mut path_buf);
        let Some(node) = self.nodes.get_mut(path_buf.as_slice()) else {
            return FastCg::Miss;
        };
        if !node.accepts_fast_cg(is_dir) {
            return FastCg::Miss;
        }
        if let [arg] = args {
            if let Some(name) = self
                .cg_names
                .get(usize::from(arg.slot))
                .and_then(Option::as_ref)
            {
                if matches!(&**name, "LINT" | "LINT2") {
                    if let Value::Int(value) = arg.value {
                        return node.set_number(name, value);
                    }
                }
            }
        }
        let prev_alpha = node.layer.alpha;
        let prev_pending_visible = (node.layer.pending_visible, node.layer.pending_visible_dirty);
        let prev_pending_alpha = (node.layer.pending_alpha, node.layer.pending_alpha_dirty);
        let prev_x = node.layer.transform.x;
        let prev_y = node.layer.transform.y;
        let prev_z = node.layer.z;

        let mut pending_visible = prev_pending_visible;
        let mut pending_alpha = prev_pending_alpha;
        let mut x = prev_x;
        let mut y = prev_y;
        let mut z = prev_z;
        let mut has_z = false;

        for a in args {
            let Some(name) = self
                .cg_names
                .get(usize::from(a.slot))
                .and_then(Option::as_deref)
            else {
                return FastCg::Miss;
            };
            match name {
                "ID" | "IDNO" => {}
                "E" => {
                    let Some(n) = int_arg(&a.value) else {
                        return FastCg::Miss;
                    };
                    pending_visible = (n != 0, true);
                }
                "A" => {
                    let Some(n) = int_arg(&a.value) else {
                        return FastCg::Miss;
                    };
                    let base = if a.offset { i64::from(prev_alpha) } else { 0 };
                    pending_alpha = (base.saturating_add(n).clamp(0, 256) as i16, true);
                }
                "X" => {
                    let v = match &a.value {
                        Value::Int(i) => *i as f64,
                        Value::Float(f) => trunc_f64_to_i64(*f) as f64,
                        Value::Str(_) => return FastCg::Miss,
                    };
                    x = if a.offset { x + v } else { v };
                }
                "Y" => {
                    let v = match &a.value {
                        Value::Int(i) => *i as f64,
                        Value::Float(f) => trunc_f64_to_i64(*f) as f64,
                        Value::Str(_) => return FastCg::Miss,
                    };
                    y = if a.offset { y + v } else { v };
                }
                "Z" => {
                    let n = match &a.value {
                        Value::Int(i) => *i,
                        Value::Float(f) => trunc_f64_to_i64(*f),
                        _ => return FastCg::Miss,
                    };
                    z = if a.offset { z + n } else { n };
                    has_z = true;
                }
                _ => return FastCg::Miss,
            }
        }

        let layer_id = node.layer.id.clone();
        let needs_z_reinsert =
            has_z && (z != prev_z || self.has_later_same_z_sibling(&layer_id, z));
        if pending_visible == prev_pending_visible
            && pending_alpha == prev_pending_alpha
            && x.to_bits() == prev_x.to_bits()
            && y.to_bits() == prev_y.to_bits()
            && !needs_z_reinsert
        {
            return FastCg::NoOp;
        }
        let next_seq = needs_z_reinsert.then(|| self.next_seq());
        let node = self
            .nodes
            .get_mut(&layer_id)
            .expect("node verified present above");
        let layer = Arc::make_mut(&mut node.layer);
        (layer.pending_visible, layer.pending_visible_dirty) = pending_visible;
        (layer.pending_alpha, layer.pending_alpha_dirty) = pending_alpha;
        layer.transform.x = x;
        layer.transform.y = y;
        layer.z = z;
        if let Some(seq) = next_seq {
            layer.seq = seq;
            self.invalidate_order(&layer_id);
        }
        FastCg::Changed
    }

    pub(crate) fn apply_cg_inner(&mut self, args: &[ArgValue]) {
        let mut id: Option<&[u8]> = None;
        let mut idno: Option<i64> = None;

        let mut params: smallvec::SmallVec<[(std::rc::Rc<str>, EngineValue, bool); 8]> =
            smallvec::SmallVec::new();
        let mut compound: smallvec::SmallVec<[(std::rc::Rc<str>, u8); 8]> =
            smallvec::SmallVec::new();
        for a in args {
            let Some(name) = self.cg_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CG", a.slot);
                continue;
            };
            if a.compound > 2 {
                compound.push((name.clone(), a.compound));
            }
            match &*name {
                "ID" => match &a.value {
                    Value::Str(b) => id = Some(b.as_slice()),
                    _ => self.arg_type("CG", "ID", "string", &a.value),
                },
                "IDNO" => match int_arg(&a.value) {
                    Some(n) => idno = Some(n),
                    None => self.arg_type("CG", "IDNO", "integer", &a.value),
                },
                _ => params.push((name, EngineValue::from_value(&a.value), a.offset)),
            }
        }
        let Some(id) = id else {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::ARG_MISSING,
                    "CG missing ID (cannot locate the layer)",
                ),
            );
            return;
        };
        self.apply_cg_resolved_with_compound(id, idno, &params, &compound);
    }

    pub fn apply_cg_resolved(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        params: &[(std::rc::Rc<str>, EngineValue, bool)],
    ) {
        self.apply_cg_resolved_with_compound(id, idno, params, &[]);
    }

    pub(crate) fn apply_cg_resolved_with_compound(
        &mut self,
        id: &[u8],
        idno: Option<i64>,
        params: &[(std::rc::Rc<str>, EngineValue, bool)],
        compound: &[(std::rc::Rc<str>, u8)],
    ) {
        if path::space_error(id) {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_INVALID_ID,
                    format!(
                        "ID `{}` holds a space (classifier error 100242): command skipped",
                        String::from_utf8_lossy(id)
                    ),
                ),
            );
            return;
        }
        let mut file_diags = Vec::new();
        let mut file = take_file(params, &mut file_diags);

        if cg_file_trace() {
            let at = self
                .cur_call
                .map(|(script, pc)| format!("s{script}@{pc}"))
                .unwrap_or_else(|| "?-@?".into());
            let key = match &file {
                Some(TextureRef::Asset(k)) => String::from_utf8_lossy(k).into_owned(),
                Some(TextureRef::SolidBlack1x1) => "<solid1x1>".into(),
                None => "<none>".into(),
                _ => "<other>".into(),
            };
            self.push_diag(
                "CG",
                error::info(
                    error::code::TEXTURE_MISSING,
                    format!(
                        "[cg-file] at={at} ID=`{}` key=`{key}`",
                        String::from_utf8_lossy(&id)
                    ),
                ),
            );
        }

        let empty_file = matches!(&file, Some(TextureRef::SolidBlack1x1));
        let dir_shaped_file = matches!(&file, Some(TextureRef::Asset(k))
            if k.last().is_some_and(|b| *b == b'/' || *b == 0x5c));
        if dir_shaped_file {
            if cg_file_trace() {
                let at = self
                    .cur_call
                    .map(|(script, pc)| format!("s{script}@{pc}"))
                    .unwrap_or_else(|| "?-@?".into());
                let key = match &file {
                    Some(TextureRef::Asset(k)) => String::from_utf8_lossy(k).into_owned(),
                    _ => String::new(),
                };
                self.push_diag(
                    "CG",
                    error::info(
                        error::code::TEXTURE_MISSING,
                        format!(
                            "[cg-file-dir] at={at} ID=`{}` key=`{key}` ⇒ solid 1x1 blank surface",
                            String::from_utf8_lossy(&id)
                        ),
                    ),
                );
            }
            file = Some(TextureRef::SolidBlack1x1);
        }
        let trailing = id.ends_with(b"/");
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        let is_dir = path::normalize_into(id, idno, trailing, &mut path_buf);
        for d in file_diags {
            self.push_diag("CG", d);
        }

        let (existing, parsed_path) = match self.nodes.get(path_buf.as_slice()) {
            Some(node) => (Some(node.layer.is_group()), node.layer.id.clone()),
            None => (None, LayerId::from_slice(&path_buf)),
        };
        let parsed = path::ParsedPath {
            path: parsed_path,
            is_dir,
        };
        if !self.parent_group_exists(&parsed.path) {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!(
                        "layer `{}`'s parent set does not exist or is not a layer group (engine error 0x18786): command rejected and nothing created",
                        parsed.path.display()
                    ),
                ),
            );
            return;
        }
        if is_dir {
            if existing == Some(false) {
                self.push_diag(
                    "CG",
                    error::recoverable(
                        error::code::LAYER_KIND,
                        format!(
                            "`{}` is already an image layer; cannot be used as a layer group",
                            parsed.path.display()
                        ),
                    ),
                );
                return;
            }
            if file.is_some() || params.iter().any(|(name, _, _)| &**name == "RID") {
                self.push_diag(
                    "CG",
                    error::recoverable(
                        error::code::LAYER_KIND,
                        format!(
                            "`{}` is a layer group; FILE/RID is invalid on a group (engine error 0x18ba0)",
                            parsed.path.display()
                        ),
                    ),
                );
                return;
            }
            if existing.is_none() {
                let creates_group = params.iter().any(|(name, _, _)| &**name == "Z")
                    && params.iter().any(|(name, _, _)| &**name == "SX")
                    && params.iter().any(|(name, _, _)| &**name == "SY");
                if !creates_group {
                    return;
                }
                self.create_group(&parsed.path);
            }
            let has_z = existing.is_some() && params.iter().any(|(name, _, _)| &**name == "Z");
            let (diags, prev_z, new_z, alpha_changed) = {
                let node = self
                    .nodes
                    .get_mut(&parsed.path)
                    .expect("group just ensured");
                let prev = (node.layer.alpha > 0, node.layer.z);
                let diags = apply_layer_params(
                    Arc::make_mut(&mut node.layer),
                    params,
                    compound,
                    true,
                    None,
                );
                (
                    diags,
                    prev.1,
                    node.layer.z,
                    (node.layer.alpha > 0) != prev.0,
                )
            };
            let z_reordered = has_z && self.reinsert_z_tail(&parsed.path, prev_z, new_z);
            if alpha_changed || z_reordered || new_z != prev_z {
                self.invalidate_order(&parsed.path);
            }
            for d in diags {
                self.push_diag("CG", d);
            }
            if params
                .iter()
                .any(|(name, _, _)| matches!(&**name, "SX" | "SY"))
            {
                self.flush_pending_ea();
            }
            self.record_mask_op(&parsed.path, params);
            return;
        }

        if existing == Some(true) {
            self.push_diag(
                "CG",
                error::recoverable(
                    error::code::LAYER_KIND,
                    format!(
                        "`{}` is already a layer group; cannot be used as an image layer",
                        parsed.path.display()
                    ),
                ),
            );
            return;
        }

        if let Some(TextureRef::Asset(key)) = &file {
            if !key.is_empty() && !self.preloaded.contains(key) {
                self.preloaded.insert(key.clone());
                self.preload_pending.insert(key.clone());
            }
        }

        if existing.is_none() {
            let has_rid = params.iter().any(|(name, _, _)| &**name == "RID");
            if file.is_none() {
                if has_rid {
                    self.push_diag(
                        "CG",
                        error::unimplemented(
                            error::code::IMAGE_RID_UNSUPPORTED,
                            "CG has only RID and the layer does not exist: the resource-map image provider is not implemented,\
                             official builds the layer via the resource tree; this kernel creates no ghost layers",
                        ),
                    );
                    return;
                }

                if cg_file_trace() {
                    self.push_diag(
                        "CG",
                        error::verbose(
                            error::code::LAYER_MISSING,
                            "CG with neither FILE nor RID and no target layer: YU-RIS 0.474 ignores every property write and creates no node",
                        ),
                    );
                }
                return;
            } else {
                if !params.iter().any(|(name, _, _)| &**name == "Z") {
                    self.push_diag(
                        "CG",
                        error::recoverable(
                            error::code::IMAGE_Z_MISSING,
                            "CG creates a layer only with FILE or RID and Z: Z is missing (engine error 0x18790)",
                        ),
                    );
                    return;
                }
                let texture = file.clone().expect("file checked above");
                self.create_image(&parsed.path, texture, None);
                if empty_file {
                    let layer = Arc::make_mut(
                        &mut self
                            .nodes
                            .get_mut(&parsed.path)
                            .expect("empty file just created the layer")
                            .layer,
                    );
                    layer.kind = LayerKind::Image {
                        size: Some(SizeU32 {
                            width: 1,
                            height: 1,
                        }),
                    };
                    layer.fill = Some([128, 128, 128, 0]);
                    layer.alpha_aware = false;
                }
            }
        } else if let Some(texture) = file {
            let replacement_size = match &texture {
                _ if empty_file => Some(SizeU32 {
                    width: 1,
                    height: 1,
                }),
                TextureRef::Asset(key) => self.asset_sizes.get(key).copied(),
                _ => None,
            };
            let resets_size = empty_file || matches!(&texture, TextureRef::Asset(_));
            let probe = self.config.cg_timing;
            let t0 = std::time::Instant::now();
            if let Some(node) = self.nodes.get_mut(&parsed.path) {
                let layer = Arc::make_mut(&mut node.layer);
                layer.texture = texture;

                layer.display_rect = None;
                if resets_size {
                    layer.kind = LayerKind::Image {
                        size: replacement_size,
                    };
                }

                layer.alpha_aware = false;
                layer.fill = if empty_file {
                    Some([128, 128, 128, 0])
                } else {
                    dir_shaped_file.then_some([0, 0, 0, 0])
                };

                layer.reset_status();
            }
            let t_swap = t0.elapsed();

            let released = self.prune_rebound_image_ops(&parsed.path, true);
            let t_img = t0.elapsed();
            self.prune_copy_log(|c| c.dest == parsed.path || released.contains(&c.id));
            let t_prune = t0.elapsed();
            self.baked_images.borrow_mut().remove(&parsed.path);

            self.glyph_chains.remove(&parsed.path);

            self.layer_tail.remove(&parsed.path);

            self.clear_layer_texts(&parsed.path);
            if probe {
                self.push_diag(
                    "CG",
                    error::verbose(
                        error::code::PERF,
                        format!(
                            "[cgdiff] id={} swap={}us prune={}us image={}us total={}us copy_log={} image_log={} nodes={}",
                            parsed.path.display(),
                            t_swap.as_micros(),
                            (t_prune - t_img).as_micros(),
                            (t_img - t_swap).as_micros(),
                            t0.elapsed().as_micros(),
                            self.copy_log.len(),
                            self.image_log.len(),
                            self.nodes.len()
                        ),
                    ),
                );
            }
        }

        let copy_rect = if params
            .iter()
            .any(|(name, _, _)| &**name == "SX" || &**name == "SY")
        {
            self.nodes.get(&parsed.path).and_then(|n| {
                n.layer
                    .display_rect
                    .map(|id| self.snapshot_display_size(id))
            })
        } else {
            None
        };
        let has_z = existing.is_some() && params.iter().any(|(name, _, _)| &**name == "Z");
        let (diags, prev_z, new_z, alpha_changed) = {
            let node = self
                .nodes
                .get_mut(&parsed.path)
                .expect("layer just ensured");
            let prev = (node.layer.alpha > 0, node.layer.z);
            let diags = apply_layer_params(
                Arc::make_mut(&mut node.layer),
                params,
                compound,
                false,
                copy_rect,
            );
            (
                diags,
                prev.1,
                node.layer.z,
                (node.layer.alpha > 0) != prev.0,
            )
        };
        let z_reordered = has_z && self.reinsert_z_tail(&parsed.path, prev_z, new_z);
        if alpha_changed || z_reordered || new_z != prev_z {
            self.invalidate_order(&parsed.path);
        }
        for d in diags {
            self.push_diag("CG", d);
        }

        if dir_shaped_file {
            if let Some(node) = self.nodes.get_mut(&parsed.path) {
                let layer = Arc::make_mut(&mut node.layer);
                if layer.fill.is_none() {
                    layer.fill = Some([0, 0, 0, 0]);
                }
            }
        }
        if empty_file {
            self.publish_empty_file_canvas(&parsed.path);
        }
        self.record_mask_op(&parsed.path, params);

        if cg_file_trace() {
            if let Some(node) = self.nodes.get(&parsed.path) {
                let l = &node.layer;
                let size = l.image_size();
                self.push_diag(
                    "CG",
                    error::verbose(
                        error::code::PERF,
                        format!(
                            "[cg-state] `{}` a={} vis={} z={} pos=({},{}) size={:?}",
                            parsed.path.display(),
                            l.alpha,
                            l.visible,
                            l.z,
                            l.transform.x,
                            l.transform.y,
                            size
                        ),
                    ),
                );
            }
        }
    }
}
