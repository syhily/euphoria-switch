use super::*;
impl GfxState {
    pub(crate) fn copy_source_unresolvable(&self, c: &CopyOp) -> bool {
        if c.has_frozen_empty_source() {
            return false;
        }
        let Some(layer) = (match &c.source {
            CopySource::Layer(id) => self.nodes.get(id),
            _ => None,
        }) else {
            return false;
        };
        if layer.layer.is_group() {
            return false;
        }
        let texture = match &c.source_texture {
            Some(t) if layer.layer.texture != *t => t,
            _ => &layer.layer.texture,
        };
        match texture {
            TextureRef::Snapshot(id) => !self.snapshot_materializable(*id, 8),
            TextureRef::None => true,
            _ => false,
        }
    }

    pub(crate) fn snapshot_materializable(&self, id: CopyId, depth: u8) -> bool {
        if self.frozen_pixels.contains_key(&id) || self.baked_copies.borrow().contains(&id) {
            return true;
        }
        if self.screen_snapshots.contains_key(&id) {
            return true;
        }
        let Some(copy) = self.copy_log.iter().rev().find(|c| c.id == id) else {
            return false;
        };
        if copy.status != OpStatus::Executable || depth == 0 {
            return false;
        }
        match &copy.source_texture {
            Some(TextureRef::Snapshot(pid)) => self.snapshot_materializable(*pid, depth - 1),
            Some(TextureRef::None) => copy.has_frozen_empty_source(),
            Some(_) => true,
            None => match &copy.source {
                CopySource::Layer(l) | CopySource::Group(l) => self.nodes.contains_key(l),
                CopySource::Screen(_) => true,
            },
        }
    }

    pub(crate) fn copy_target_is_clear(&self, dest: &LayerId) -> bool {
        if self.layer_fill(dest).is_some_and(|fill| {
            fill.rgba == [0; 4] && (fill.covered == fill.canvas || fill.padding == [0; 4])
        }) {
            return true;
        }
        let Some(node) = self.nodes.get(dest) else {
            return false;
        };
        if self
            .text_draws
            .get(dest)
            .is_some_and(|texts| !texts.draws.is_empty())
            || (self.text_surface.layer.as_ref() == Some(dest)
                && !self.text_surface.glyphs.is_empty())
        {
            return false;
        }
        let Some(clear) = self
            .image_log
            .iter()
            .rev()
            .find(|op| op.target.as_ref().unwrap_or(&op.source) == dest)
        else {
            return false;
        };
        clear.status == OpStatus::Executable
            && clear.action == ImageAction::RectPaint3
            && clear
                .target_base
                .as_ref()
                .is_some_and(|base| base.texture == node.layer.texture)
            && !clear.region_from_fixed
            && clear.x.is_none()
            && clear.y.is_none()
            && clear.x2.is_none()
            && clear.y2.is_none()
            && clear.set.as_ref().and_then(EngineValue::as_int) == Some(0)
            && !self
                .copy_log
                .iter()
                .rev()
                .take_while(|copy| copy.seq > clear.seq)
                .any(|copy| &copy.dest == dest && copy.status == OpStatus::Executable)
    }

    pub fn snapshot_readers(&self) -> rustc_hash::FxHashMap<CopyId, u64> {
        let mut reads = rustc_hash::FxHashMap::<CopyId, u64>::default();

        for (id, seqs) in &self.snapshot_reads {
            if let Some(&(seq, _)) = seqs.last() {
                reads.insert(*id, seq);
            }
        }
        #[cfg(debug_assertions)]
        {
            let oracle = self.scan_snapshot_readers();
            debug_assert_eq!(
                reads, oracle,
                "the snapshot_reads index disagrees with a full scan (index maintenance missed a log path)"
            );
        }
        for node in self.nodes.values() {
            if let TextureRef::Snapshot(id) = node.layer.texture {
                reads.insert(id, u64::MAX);
            }
        }
        if !self.screen_snapshots.is_empty() {
            for (id, snapshot) in &self.screen_snapshots {
                if snapshot.frame == self.frame {
                    reads.insert(*id, u64::MAX);
                }
            }
        }
        reads
    }

    #[cfg(debug_assertions)]
    pub fn scan_snapshot_readers(&self) -> rustc_hash::FxHashMap<CopyId, u64> {
        let mut reads = rustc_hash::FxHashMap::<CopyId, u64>::default();
        {
            let mut note = |id: CopyId, seq: u64| {
                let slot = reads.entry(id).or_default();
                *slot = (*slot).max(seq);
            };
            for op in &self.image_log {
                if op.status != OpStatus::Executable {
                    continue;
                }
                if let Some(TextureRef::Snapshot(id)) = op.source_texture {
                    note(id, op.seq);
                }
            }
            for copy in &self.copy_log {
                if copy.status != OpStatus::Executable {
                    continue;
                }
                if let Some(TextureRef::Snapshot(id)) = copy.source_texture {
                    note(id, copy.seq);
                }
            }
        }
        reads
    }

    pub fn prune_rebound_image_ops(
        &mut self,
        dest: &LayerId,
        file_reset: bool,
    ) -> rustc_hash::FxHashSet<CopyId> {
        let mut released = rustc_hash::FxHashSet::default();

        if !file_reset && !self.image_target_counts.contains_key(dest) {
            return released;
        }
        if file_reset {
            let mut dropped: Vec<ImageOp> = Vec::new();
            self.image_log.retain(|op| {
                let target = op.target.as_ref().unwrap_or(&op.source);
                let snapshot = match op.source_texture {
                    Some(TextureRef::Snapshot(id)) => Some(id),
                    _ => None,
                };
                if &op.source != target && target == dest {
                    released.extend(snapshot);
                    dropped.push(op.clone());
                    return false;
                }

                let immutable_source = matches!(
                    op.source_texture,
                    Some(TextureRef::Snapshot(_) | TextureRef::Asset(_) | TextureRef::Movie { .. })
                );
                let keep = &op.source != dest || target == dest || immutable_source;
                if !keep {
                    dropped.push(op.clone());
                }
                keep
            });
            for op in &dropped {
                self.index_forget_image(op);
            }
        }

        let reads = self.snapshot_readers();
        let mut dropped: Vec<ImageOp> = Vec::new();
        self.image_log.retain(|op| {
            let target = op.target.as_ref().unwrap_or(&op.source);
            let base = op.target_base.as_ref().map(|base| &base.texture);
            if target != dest {
                let Some(TextureRef::Snapshot(id)) = base else {
                    return true;
                };
                if target != &op.source || reads.contains_key(id) {
                    return true;
                }
                let keep = self
                    .nodes
                    .get(target)
                    .is_some_and(|node| node.layer.texture == TextureRef::Snapshot(*id));
                if !keep {
                    dropped.push(op.clone());
                }
                return keep;
            }
            let keep = matches!(base, Some(TextureRef::Snapshot(id))
                if reads.get(id).is_some_and(|&read| op.seq < read));
            if !keep {
                dropped.push(op.clone());
            }
            keep
        });
        for op in &dropped {
            self.index_forget_image(op);
        }

        released.retain(|id| !reads.contains_key(id));
        released
    }

    pub(crate) fn layer_pixel_alpha(&self, layer: &Layer) -> bool {
        layer.alpha_aware
            || match &layer.texture {
                TextureRef::Asset(key) => self.resident_assets.has_alpha_channel(key),
                _ => false,
            }
    }

    pub(crate) fn bind_copy(
        &mut self,
        kind: CopyKind,
        source: &LayerId,
        dest: &LayerId,
        copy_id: CopyId,
        status: OpStatus,
    ) {
        if kind == CopyKind::Copy && source != dest {
            let attrs = Arc::clone(&self.nodes[source].layer);
            if let Some(node) = self.nodes.get_mut(dest) {
                copy_attributes(&attrs, Arc::make_mut(&mut node.layer));
            }
        }
        if status == OpStatus::Executable && dest != source {
            self.clear_layer_texts(dest);
        }

        let copied_flag = (!matches!(kind, CopyKind::TexCopy | CopyKind::TexSsCopy))
            .then(|| self.nodes.get(source).is_some_and(|n| n.layer.alpha_aware));
        if let Some(node) = self.nodes.get_mut(dest) {
            let layer = Arc::make_mut(&mut node.layer);
            layer.texture = TextureRef::Snapshot(copy_id);
            if let Some(flag) = copied_flag {
                layer.alpha_aware = flag;
            }

            layer.kind = LayerKind::Image { size: None };
            layer.display_rect = Some(copy_id);
            layer.fill = None;
            layer.set_texture_status(match status {
                OpStatus::Executable => LayerStatus::Executable,
                OpStatus::Unimplemented(why) => LayerStatus::Unimplemented(why),
            });
        }
        self.invalidate_order(dest);
        if status != OpStatus::Executable {
            let why = match status {
                OpStatus::Unimplemented(why) => why,
                OpStatus::Executable => unreachable!(),
            };
            self.push_diag(
                "CGACT",
                error::unimplemented(
                    error::code::COPY_UNSUPPORTED,
                    format!("{} not executed: {why}", kind.name()),
                ),
            );
        }
    }

    pub fn lookup_copy(&self, id: CopyId) -> Option<&CopyOp> {
        let index = self.copy_log.binary_search_by_key(&id, |c| c.id).ok()?;
        self.copy_log.get(index)
    }

    pub(crate) fn image_target_base(&self, target: &LayerId) -> Option<ImageTargetBase> {
        self.nodes.get(target).map(|n| ImageTargetBase {
            texture: n.layer.texture.clone(),
            fill: n.layer.fill,
            size: n.layer.image_size(),
        })
    }

    pub(crate) fn set_scaled_size(&mut self, id: &LayerId, size: SizeU32) {
        if let Some(node) = self.nodes.get_mut(id) {
            let layer = Arc::make_mut(&mut node.layer);
            layer.kind = LayerKind::Image { size: Some(size) };
            layer.display_rect = None;
            self.invalidate_order(id);
        }
    }

    pub(crate) fn scale_identity(edit: &SurfaceEdit<'_>) -> Option<ScaleEdit> {
        match edit {
            SurfaceEdit::Scale(_, size, linear, region) => Some(ScaleEdit::Scale {
                size: *size,
                linear: *linear,
                region: *region,
            }),
            SurfaceEdit::ScaleHundredths(_, size, region) => Some(ScaleEdit::Hundredths {
                size: *size,
                region: *region,
            }),
            SurfaceEdit::Size4(_, size, region, supersample) => Some(ScaleEdit::Size4 {
                size: *size,
                region: *region,
                supersample: *supersample,
            }),
            _ => None,
        }
    }

    pub(crate) fn transition_covers_target(&self, op: &ImageOp) -> bool {
        let is_t2 = op.action == ImageAction::Other("transition2");
        let anchored_t1 =
            op.action == ImageAction::Other("transition") && (op.x.is_some() || op.y.is_some());
        if !is_t2 && !anchored_t1 {
            return false;
        }
        let target = op.target.as_ref().unwrap_or(&op.source);
        if target == &op.source
            || op.source2.as_ref() == Some(target)
            || op.source3.as_ref() == Some(target)
        {
            return false;
        }
        let Some(target_size) = self.layer_surface_size(target) else {
            return false;
        };
        if target_size.width == 0 || target_size.height == 0 {
            return false;
        }

        for old in &self.image_log {
            if old.action.is_scale() {
                let old_target = old.target.as_ref().unwrap_or(&old.source);
                if old_target == target || old_target == &op.source {
                    return false;
                }
            }
        }
        let Some(from_size) = self.layer_surface_size(&op.source) else {
            return false;
        };
        if from_size.width == 0 || from_size.height == 0 {
            return false;
        }
        let dx = op.x.map_or(0, |v| v.round() as i64);
        let dy = op.y.map_or(0, |v| v.round() as i64);
        let x_start = dx.max(0);
        let y_start = dy.max(0);
        let x_end = dx.saturating_add(i64::from(from_size.width));
        let y_end = dy.saturating_add(i64::from(from_size.height));
        x_start == 0
            && y_start == 0
            && x_end >= i64::from(target_size.width)
            && y_end >= i64::from(target_size.height)
    }
}
