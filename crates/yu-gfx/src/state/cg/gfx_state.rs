use super::*;
impl GfxState {
    pub fn set_asset_size(&mut self, key: &[u8], size: SizeU32) {
        self.invalidate_frame();
        self.asset_sizes.insert(key.to_vec(), size);
        if size.width == 0 || size.height == 0 {
            return;
        }

        let pending: Vec<(CopyId, CopyRegion)> = self
            .snapshot_files
            .iter()
            .filter(|(id, file)| file.as_slice() == key && !self.snapshot_sizes.contains_key(id))
            .map(|(id, _)| {
                (
                    *id,
                    self.snapshot_regions
                        .get(id)
                        .copied()
                        .unwrap_or(CopyRegion::Full),
                )
            })
            .collect();
        for (id, region) in pending {
            if let Some((display, origin)) = snapshot_region_display(size, region) {
                self.snapshot_sizes.insert(id, display);
                if let Some(origin) = origin {
                    self.snapshot_origins.insert(id, origin);
                }
            }
        }
    }

    pub fn set_layer_asset(&mut self, id: &LayerId, key: Vec<u8>, size: SizeU32) -> bool {
        self.invalidate_frame();
        self.asset_sizes.insert(key.clone(), size);

        let mut created = false;
        if !self.nodes.contains_key(id) {
            if !self.parent_group_exists(id) {
                self.push_diag(
                    "LOAD",
                    error::recoverable(
                        error::code::LAYER_MISSING,
                        format!(
                            "LOAD layer `{}`'s parent set does not exist or is not a layer group (engine error 0x18786): layer not created",
                            id.display()
                        ),
                    ),
                );
                return false;
            }
            self.create_image(id, TextureRef::Asset(key.clone()), Some(size));
            created = true;
        }
        self.push_diag(
            "LOAD",
            error::verbose(
                error::code::TEXTURE_MISSING,
                format!(
                    "LOAD[ID] layer `{}` image {}x{} (created={created})",
                    id.display(),
                    size.width,
                    size.height
                ),
            ),
        );
        let Some(node) = self.nodes.get_mut(id) else {
            return false;
        };
        let layer = Arc::make_mut(&mut node.layer);
        layer.texture = TextureRef::Asset(key);

        layer.display_rect = None;
        layer.kind = LayerKind::Image { size: Some(size) };
        layer.fill = None;

        layer.alpha = 256;
        layer.pending_alpha = 0;
        layer.pending_alpha_dirty = false;
        layer.visible = true;
        layer.pending_visible = false;
        layer.pending_visible_dirty = false;
        layer.reset_status();
        self.invalidate_order(id);
        true
    }

    pub fn set_font_families(&mut self, families: Vec<Vec<u8>>) {
        self.invalidate_frame();
        self.font_families = families;
    }

    pub fn set_font_selection_meta(
        &mut self,
        default_name: Option<Vec<u8>>,
        engine_families: Vec<Vec<u8>>,
    ) {
        self.font_default_name = default_name;
        self.font_engine_families = engine_families;
    }

    pub fn asset_size(&self, key: &[u8]) -> Option<SizeU32> {
        self.asset_sizes.get(key).copied()
    }

    pub fn set_text_rasterizer(
        &mut self,
        rasterize: impl FnMut(&TextDraw) -> Option<TextPaint> + 'static,
    ) {
        self.text_rasterizer = Some(Box::new(rasterize));
    }

    pub fn set_glyph_loader(
        &mut self,
        load: impl Fn(&[u8]) -> Option<std::rc::Rc<crate::surface::Texture>> + 'static,
    ) {
        self.glyph_loader = Some(Box::new(load));
    }

    pub fn set_asset_loader(
        &mut self,
        load: impl Fn(&[u8]) -> Option<std::rc::Rc<crate::surface::Texture>> + 'static,
    ) {
        self.asset_loader = Some(Box::new(load));
    }

    pub(crate) fn resident_asset(&self, key: &[u8]) -> Option<crate::FrozenAsset> {
        if let Some(asset) = self.resident_assets.freeze(key) {
            return Some(asset);
        }
        if self.resident_assets.is_missing(key) {
            return None;
        }
        let pixels = self.asset_loader.as_ref()?(key)?;
        self.resident_assets
            .publish(std::rc::Rc::from(key), &pixels);
        self.resident_assets.freeze(key)
    }

    pub fn resident_assets(&self) -> crate::ResidentAssets {
        self.resident_assets.clone()
    }

    pub fn frozen_surface(&self, id: CopyId) -> Option<&crate::FrozenSurface> {
        self.frozen_pixels.get(&id).map(|version| &version.surface)
    }

    pub(crate) fn indirect_readers<'a>(
        screens: &'a BTreeMap<CopyId, Arc<crate::frame::ScreenSnapshot>>,
        copies: &'a [CopyOp],
        images: &'a [ImageOp],
    ) -> impl Iterator<Item = CopyId> + 'a {
        let bases = copies
            .iter()
            .filter_map(|op| op.dest_texture_before.as_ref())
            .chain(
                images
                    .iter()
                    .filter_map(|op| op.target_base.as_ref().map(|base| &base.texture)),
            );
        screens
            .values()
            .flat_map(|snap| snap.snapshot_textures.iter().copied())
            .chain(bases.filter_map(|texture| match texture {
                TextureRef::Snapshot(id) => Some(*id),
                _ => None,
            }))
    }

    pub(crate) fn retire_orphan_copies(&mut self) {
        let mut orphaned: rustc_hash::FxHashSet<_> = self
            .copy_log
            .iter()
            .filter(|op| {
                !self.nodes.contains_key(&op.dest) && !self.snapshot_reads.contains_key(&op.id)
            })
            .map(|op| op.id)
            .collect();
        if orphaned.is_empty() {
            return;
        }
        for id in Self::indirect_readers(&self.screen_snapshots, &self.copy_log, &self.image_log) {
            orphaned.remove(&id);
        }
        if orphaned.is_empty() {
            return;
        }
        for node in self.nodes.values() {
            if let TextureRef::Snapshot(id) = node.layer.texture {
                orphaned.remove(&id);
            }
            if let Some(id) = node.layer.display_rect {
                orphaned.remove(&id);
            }
        }
        if !orphaned.is_empty() {
            self.prune_copy_log(|op| orphaned.contains(&op.id));
        }
    }

    pub(crate) fn retire_frozen_pixels(&mut self) {
        if self.frozen_pixels.is_empty() {
            self.image_results.clear();
            return;
        }
        let mut pinned = None;
        self.frozen_pixels.retain(|id, version| {
            if self
                .nodes
                .get(&version.owner)
                .is_some_and(|node| node.layer.texture == TextureRef::Snapshot(*id))
                || self.snapshot_reads.contains_key(id)
            {
                return true;
            }
            pinned
                .get_or_insert_with(|| {
                    Self::indirect_readers(&self.screen_snapshots, &self.copy_log, &self.image_log)
                        .collect::<rustc_hash::FxHashSet<_>>()
                })
                .contains(id)
        });
        self.image_results
            .retain(|_, result| self.frozen_pixels.contains_key(&result.result));
    }

    pub fn apply_numbered_cg(&mut self, batch: yu_model::event::NumberedCg<'_>) {
        let property = self
            .cg_names
            .get(usize::from(batch.slot))
            .and_then(Option::as_ref)
            .filter(|name| matches!(name.as_ref(), "LINT" | "LINT2") && !cg_file_trace())
            .cloned();
        let simple_prefix = !batch.prefix.is_empty()
            && !batch.prefix.starts_with(b":")
            && !batch.prefix.contains(&b'/')
            && !batch.suffix.contains(&b'/')
            && batch.suffix.last().is_some_and(u8::is_ascii_digit);
        let mut path = Vec::with_capacity(64);
        path.extend_from_slice(b":/W0/");
        let base = path.len();
        path.extend_from_slice(batch.prefix);
        let start = path.len();
        if !batch.names.is_empty() {
            self.frame = batch.frame;
        }
        let mut changed = false;
        for (i, name) in batch.names.iter().enumerate() {
            path.truncate(start);
            path.extend_from_slice(name);
            path.extend_from_slice(batch.suffix);
            let value = (i + 1) as i64;
            if let Some(property) = &property {
                if simple_prefix && !name.contains(&b'/') {
                    if let Some(node) = self
                        .nodes
                        .get_mut(path.as_slice())
                        .filter(|n| n.accepts_fast_cg(false))
                    {
                        changed |= matches!(node.set_number(property, value), FastCg::Changed);
                        continue;
                    }
                }
            }
            if changed {
                self.invalidate_frame();
                changed = false;
            }
            let arg = ArgValue::new(batch.slot, Value::Int(value));
            self.apply_cg_parts(
                &path[base..],
                None,
                &[arg],
                batch.frame,
                Some(batch.script),
                Some(batch.pc),
            );
        }
        if changed {
            self.invalidate_frame();
        }
    }

    pub(crate) fn publish_empty_file_canvas(&mut self, path: &LayerId) {
        let Some(size) = self
            .nodes
            .get(path)
            .and_then(|node| node.layer.image_size())
        else {
            return;
        };
        let Some(fill) = crate::FrozenFill::empty_file_canvas(size) else {
            return;
        };
        let id = CopyId(self.next_copy());
        self.frozen_pixels.insert(
            id,
            FrozenVersion {
                owner: path.clone(),
                surface: crate::FrozenSurface::Fill(fill),
                tinted_glyph: false,
            },
        );
        let layer = Arc::make_mut(
            &mut self
                .nodes
                .get_mut(path)
                .expect("empty file layer exists")
                .layer,
        );
        layer.texture = TextureRef::Snapshot(id);
        layer.fill = None;

        layer.alpha_aware = false;
    }

    pub fn apply_cgend(&mut self, args: &[ArgValue]) {
        let mut id: Option<&[u8]> = None;
        let mut idno: Option<i64> = None;
        for a in args {
            let Some(name) = self.cgend_names.get(usize::from(a.slot)).cloned().flatten() else {
                self.arg_slot_missing("CGEND", a.slot);
                continue;
            };
            match &*name {
                "ID" => match &a.value {
                    Value::Str(b) => id = Some(b.as_slice()),
                    _ => self.arg_type("CGEND", "ID", "string", &a.value),
                },
                "IDNO" => match int_arg(&a.value) {
                    Some(n) => idno = Some(n),
                    None => self.arg_type("CGEND", "IDNO", "integer", &a.value),
                },
                _ => {}
            }
        }
        let Some(id) = id else {
            self.push_diag(
                "CGEND",
                error::recoverable(error::code::ARG_MISSING, "CGEND missing ID"),
            );
            return;
        };
        let mut path_buf = smallvec::SmallVec::<[u8; 64]>::new();
        path::normalize_into(id, idno, id.ends_with(b"/"), &mut path_buf);
        if path::space_error(id) {
            self.push_diag(
                "CGEND",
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
        if path_buf.as_slice() == b":/" {
            self.push_diag(
                "CGEND",
                error::recoverable(error::code::LAYER_INVALID_ID, "cannot delete the root `:/`"),
            );
            return;
        }
        let Some(existing_id) = self
            .nodes
            .get(path_buf.as_slice())
            .map(|n| n.layer.id.clone())
        else {
            self.push_diag(
                "CGEND",
                error::verbose(
                    error::code::LAYER_ALREADY_ABSENT,
                    "deleting layer that never existed (idempotent no-op)",
                ),
            );
            return;
        };
        let removed = self.remove_subtree(&existing_id);

        self.pending_removed.extend(removed.iter().cloned());

        if self.text_draws.keys().any(|id| removed.contains(id)) {
            self.text_draws.retain(|id, _| !removed.contains(id));
            self.bump_text_draws();
        }
        if self
            .text_surface
            .layer
            .as_ref()
            .is_some_and(|layer| removed.contains(layer))
        {
            let rev = self.text_surface.rev.wrapping_add(1);
            self.text_surface = TextSurface {
                rev,
                ..TextSurface::default()
            };
            self.text_pending = None;
        }
        if existing_id.as_bytes() == b":/W0" && !self.nodes.contains_key(b":/W0".as_slice()) {
            self.ensure_w0();
        }
    }

    pub(crate) fn create_cgact_target(
        &mut self,
        path: &LayerId,
        texture: TextureRef,
        size: Option<SizeU32>,
    ) -> bool {
        if !self.parent_group_exists(path) {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::LAYER_MISSING,
                    format!(
                        "CGACT target `{}`'s parent set does not exist or is not a layer group (engine error 0x18786): target not created",
                        path.display()
                    ),
                ),
            );
            return false;
        }
        self.create_image(path, texture, size);
        if let Some(node) = self.nodes.get_mut(path) {
            std::sync::Arc::make_mut(&mut node.layer).z = 1;
        }
        true
    }

    pub fn create_image(&mut self, path: &LayerId, texture: TextureRef, size: Option<SizeU32>) {
        if self.nodes.contains_key(path) {
            return;
        }

        self.glyph_chains.remove(path);
        self.layer_tail.remove(path);

        self.baked_images.borrow_mut().remove(path);

        let frame_start = self.frame_start_seq;
        if self.image_target_counts.contains_key(path)
            || self.image_source_counts.contains_key(path)
        {
            let previous_len = self.image_log.len();
            self.image_log.retain(|i| {
                let target = i.target.as_ref().unwrap_or(&i.source);
                if target == path {
                    return i.seq >= frame_start;
                }
                if i.source == *path {
                    let immutable_source = matches!(
                        i.source_texture,
                        Some(
                            TextureRef::Snapshot(_)
                                | TextureRef::Asset(_)
                                | TextureRef::Movie { .. }
                        )
                    );
                    return i.seq >= frame_start || immutable_source;
                }
                true
            });
            if self.image_log.len() != previous_len {
                self.rebuild_log_indices();
            }
        }
        let layer = Layer {
            id: path.clone(),
            seq: self.next_seq(),
            z: 0,
            alpha: 256,
            pending_alpha: 0,
            pending_alpha_dirty: false,
            blend: BlendMode::Normal,
            visible: true,
            pending_visible: false,
            pending_visible_dirty: false,
            kind: LayerKind::Image { size },
            texture,
            display_rect: None,
            fill: None,
            parts: Vec::new(),
            transform: Default::default(),
            mask: None,
            transition: None,
            clip: None,
            tex: 0,
            alpha_aware: false,
            movie: None,
            status: LayerStatus::Executable,
            texture_status: LayerStatus::Executable,
            param_status: LayerStatus::Executable,
            extra: BTreeMap::new(),
        };
        self.insert_node(path, layer);
    }
}
