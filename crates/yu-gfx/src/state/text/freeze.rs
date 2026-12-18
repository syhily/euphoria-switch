use super::*;
impl GfxState {
    pub fn layer_fill(&self, id: &LayerId) -> Option<crate::FrozenFill> {
        match self.layer_surface(id)? {
            crate::FrozenSurface::Fill(fill) => Some(fill),
            _ => None,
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
}
