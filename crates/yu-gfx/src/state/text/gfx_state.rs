use super::*;
impl GfxState {
    pub fn layer_fill(&self, id: &LayerId) -> Option<crate::FrozenFill> {
        match self.layer_surface(id)? {
            crate::FrozenSurface::Fill(fill) => Some(fill),
            _ => None,
        }
    }

    pub(crate) fn current_text_codec(&self) -> yu_format::Codec {
        self.text_codec
    }

    pub(crate) fn bump_text_draws(&mut self) {
        self.text_draws_rev = self.text_draws_rev.wrapping_add(1);
    }

    pub(crate) fn paint_command_text(&mut self, target: &LayerId, draw: &TextDraw) -> bool {
        if self.text_rasterizer.is_none()
            || (self.text_surface.layer.as_ref() == Some(target)
                && !self.text_surface.glyphs.is_empty())
        {
            return false;
        }
        let Some(paint) = self
            .text_rasterizer
            .as_mut()
            .and_then(|rasterize| rasterize(draw))
        else {
            return false;
        };
        self.draw_pixels(target, paint.as_ref())
    }

    pub(crate) fn draw_pixels(&mut self, target: &LayerId, paint: &PixelPaint<'_>) -> bool {
        if !self.update_surface(target, None, SurfaceEdit::Draw(paint)) {
            return false;
        }
        self.glyph_chains.remove(target);
        self.next_texture_seq();
        true
    }

    pub fn push_text_draw(&mut self, target: &LayerId, draw: TextDraw) {
        let (dropped, changed) = {
            let texts = self.text_draws.entry(target.clone()).or_default();
            let before = texts.dropped;
            let changed = texts.push(draw);
            (texts.dropped - before, changed)
        };
        if changed {
            self.text_revision_seq = self.text_revision_seq.wrapping_add(1);
            let seq = self.text_revision_seq;
            if let Some(texts) = self.text_draws.get_mut(target) {
                texts.revision = seq;
            }
            self.bump_text_draws();
        }
        if dropped > 0 {
            self.push_diag(
                "CGACT",
                error::recoverable(
                    error::code::TEXT_UNSUPPORTED,
                    format!(
                        "text draws for one layer hit the {MAX_TEXT_DRAWS_PER_LAYER} cap; dropped the oldest {dropped}",
                    ),
                ),
            );
        }
    }

    pub(crate) fn reclaim_glyph_chain(&mut self, dest: &LayerId) {
        let Some(chain) = self.glyph_chains.get(dest) else {
            return;
        };
        if !chain.merged {
            return;
        }
        let Some(copy_id) = chain.copy_id else {
            return;
        };
        let meido_seq = chain.meido_seq;
        let snap = TextureRef::Snapshot(copy_id);

        if let Some(seqs) = self.snapshot_reads.get(&copy_id) {
            if seqs.iter().any(|(seq, _)| Some(*seq) != meido_seq) {
                return;
            }
        }
        for (id, node) in &self.nodes {
            if id != dest && node.layer.texture == snap {
                return;
            }
        }
        for snapshot in self.screen_snapshots.values() {
            if snapshot.snapshot_textures.contains(&copy_id) {
                return;
            }
        }

        if let Ok(pos) = self.copy_log.binary_search_by_key(&copy_id, |c| c.id) {
            let removed = self.copy_log.remove(pos);
            self.index_forget_copy(&removed);
        }
        if let Some(seq) = meido_seq {
            if let Ok(pos) = self.image_log.binary_search_by_key(&seq, |op| op.seq) {
                let removed = self.image_log.remove(pos);
                self.index_forget_image(&removed);
            }
        }

        self.release_copy_metadata(copy_id);
    }

    pub(crate) fn release_copy_metadata(&mut self, copy_id: CopyId) {
        self.baked_copies.borrow_mut().remove(&copy_id);
        self.snapshot_sizes.remove(&copy_id);
        self.snapshot_origins.remove(&copy_id);
        self.snapshot_regions.remove(&copy_id);
        self.snapshot_files.remove(&copy_id);
        self.snapshot_sources.remove(&copy_id);
    }

    pub(crate) fn freeze_glyph_input(
        &self,
        source: &LayerId,
        region: CopyRegion,
    ) -> Result<Option<crate::FrozenSurface>, ()> {
        let Some(layer) = self.layer(source) else {
            return Ok(None);
        };
        if self.surface_has_pending_draws(source) {
            return Ok(None);
        }
        let TextureRef::Asset(key) = &layer.texture else {
            return Ok(self.layer_surface(source));
        };
        if let Some(asset) = self.resident_assets.freeze(key) {
            return Ok(Some(crate::FrozenSurface::Asset(asset)));
        }
        let Some(load) = self.glyph_loader.as_ref() else {
            return Ok(None);
        };
        if region == CopyRegion::Full
            && self
                .asset_size(key)
                .is_some_and(|s| s.width > 512 || s.height > 512)
        {
            return Ok(None);
        }
        let pixels = load(key).ok_or(())?;
        let asset =
            crate::FrozenAsset::from_pixels(std::rc::Rc::from(key.as_slice()), pixels).ok_or(())?;
        Ok(Some(crate::FrozenSurface::Asset(asset)))
    }

    pub(crate) fn freeze_cold_copy_input(&self, source: &LayerId) -> Option<crate::FrozenSurface> {
        let layer = self.layer(source)?;
        let TextureRef::Asset(key) = &layer.texture else {
            return None;
        };
        if self
            .asset_size(key)
            .or_else(|| layer.image_size())
            .is_some_and(|size| {
                u64::from(size.width) * u64::from(size.height) > 128 * 1024 * 1024 / 4
            })
        {
            return None;
        }
        let pixels = self.glyph_loader.as_ref()?(key)?;
        crate::FrozenAsset::from_pixels(std::rc::Rc::from(key.as_slice()), pixels)
            .map(crate::FrozenSurface::Asset)
    }

    pub(crate) fn glyph_cell_candidate(
        &self,
        source: &LayerId,
        dest: &LayerId,
        x: Option<f64>,
        y: Option<f64>,
        x2: Option<f64>,
        y2: Option<f64>,
    ) -> Option<GlyphChain> {
        if source == dest {
            return None;
        }

        if self
            .text_draws
            .get(source)
            .is_some_and(|texts| !texts.draws.is_empty())
        {
            return None;
        }
        let region = match (x, y, x2, y2) {
            (None, None, None, None) => None,
            (Some(x), Some(y), Some(x2), Some(y2)) => {
                let (cx, cy) = (x.round() as i64, y.round() as i64);
                let (cw, ch) = (x2.round() as i64 - cx + 1, y2.round() as i64 - cy + 1);
                if cx < 0 || cy < 0 || !(1..=512).contains(&cw) || !(1..=512).contains(&ch) {
                    return None;
                }
                Some((cx as u32, cy as u32, cw as u32, ch as u32))
            }
            _ => return None,
        };

        let (asset, snapshot_cell, snapshot_size) =
            match self.nodes.get(source).map(|n| &n.layer.texture) {
                Some(TextureRef::Asset(key)) => (key.clone(), None, None),
                Some(TextureRef::Snapshot(parent)) if region.is_none() => {
                    let key = self.snapshot_files.get(parent)?.clone();
                    let size = self.snapshot_display_size(*parent)?;
                    let (ox, oy) = self.snapshot_origins.get(parent).copied().unwrap_or((0, 0));
                    if ox < 0 || oy < 0 || size.width == 0 || size.height == 0 {
                        return None;
                    }
                    (
                        key,
                        Some((ox as u32, oy as u32, size.width, size.height)),
                        Some(size),
                    )
                }
                _ => return None,
            };
        let dest_node = self.nodes.get(dest)?;
        if dest_node.layer.is_group() {
            return None;
        }

        let known = self.glyph_chains.contains_key(dest);
        let empty = known
            || matches!(
                dest_node.layer.texture,
                TextureRef::SolidBlack1x1 | TextureRef::None
            );
        if !empty {
            return None;
        }

        if let Some(cell) = region {
            return Some(GlyphChain {
                asset,
                cell: Some(cell),
                width: cell.2,
                height: cell.3,
                tint: None,
                copy_id: None,
                meido_seq: None,
                merged: false,
            });
        }

        if let (Some(cell), Some(size)) = (snapshot_cell, snapshot_size) {
            return Some(GlyphChain {
                asset,
                cell: Some(cell),
                width: size.width,
                height: size.height,
                tint: None,
                copy_id: None,
                meido_seq: None,
                merged: false,
            });
        }
        let size = self.asset_sizes.get(&asset).copied()?;
        if size.width == 0 || size.height == 0 || size.width > 512 || size.height > 512 {
            return None;
        }
        Some(GlyphChain {
            asset,
            cell: None,
            width: size.width,
            height: size.height,
            tint: None,
            copy_id: None,
            meido_seq: None,
            merged: false,
        })
    }

    pub(crate) fn source_text_snapshot(&self, source: &LayerId) -> (Vec<TextDraw>, u64) {
        let Some(texts) = self.text_draws.get(source) else {
            return (Vec::new(), 0);
        };
        if texts.draws.is_empty() {
            return (Vec::new(), 0);
        }
        let mut signature = 0xcbf2_9ce4_8422_2325_u64;
        for draw in &texts.draws {
            signature ^= draw.fingerprint();
            signature = signature.wrapping_mul(0x100_0000_01b3);
        }
        (texts.draws.iter().cloned().collect(), signature)
    }

    pub(crate) fn apply_font(&mut self, args: &[ArgValue]) {
        let resolved = self.resolved_owned("FONT", args);
        for r in resolved {
            let Some(name) = r.name.as_deref() else {
                self.arg_slot_missing("FONT", r.slot);
                continue;
            };
            match name {
                "NAME" => match &r.value {
                    Value::Str(b) if b.is_empty() => {
                        self.style.name = None;
                        self.style.font_no = None;
                    }
                    Value::Str(b) => self.style.name = Some(b.clone()),
                    _ => self.arg_type("FONT", name, "string", &r.value),
                },
                "COLOR" => match int_arg(&r.value) {
                    Some(n) => self.style.color = clamp_color(n),
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "COLOR2" => match int_arg(&r.value) {
                    Some(n) if n < 0 => self.style.color2 = None,
                    Some(n) => self.style.color2 = Some(clamp_color(n)),
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "SX" => match int_arg(&r.value) {
                    Some(n) => self.style.size_x = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "SY" => match int_arg(&r.value) {
                    Some(n) => self.style.size_y = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "SIZE" => match int_arg(&r.value) {
                    Some(n) => {
                        self.style.size_x = n;
                        self.style.size_y = n;
                    }
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "BOLD" => self.style.bold = flag_value(&r.value),
                "ANTIALIASING" => self.style.antialias = flag_value(&r.value),
                "DRAWMODE" => match int_arg(&r.value) {
                    Some(n) => self.style.draw_mode = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "GRADATION" => match int_arg(&r.value) {
                    Some(n) => self.style.gradation = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },
                "ROTATION" => match int_arg(&r.value) {
                    Some(n) => self.style.rotation = n,
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "NO" => match int_arg(&r.value) {
                    Some(n) => {
                        self.style.font_no = Some(n);
                    }
                    None => self.arg_type("FONT", name, "integer", &r.value),
                },

                "BNO" => {
                    if let Some(n) = int_arg(&r.value) {
                        self.select_style_slot(n);
                    }
                }
                _ => self.push_diag(
                    "FONT",
                    error::unimplemented(
                        error::code::PARAM_NONVISUAL,
                        format!("FONT argument `{name}` is unclassified"),
                    ),
                ),
            }
        }

        self.style.clamp();

        self.text_layout_cache.borrow_mut().take();
    }

    pub(crate) fn select_style_slot(&mut self, slot: i64) {
        let n = slot.clamp(0, (self.style_slots.len() - 1) as i64) as usize;
        if n == self.style_slot {
            return;
        }

        self.style_slots[self.style_slot] = self.style.clone();
        self.style = self.style_slots[n].clone();
        self.style_slot = n;
        self.text_layout_cache.borrow_mut().take();
    }
}
