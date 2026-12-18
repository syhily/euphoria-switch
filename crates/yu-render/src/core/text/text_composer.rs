mod caches;
mod compose;
mod decode;
mod fonts;
mod paint;

mod config;

use super::*;

pub struct TextComposer {
    pub renderer: Option<FontRenderer>,

    pub(super) failure: Option<String>,

    pub faces: FxHashMap<FaceKey, Option<(yu_font::FaceId, FaceFallback)>>,

    pub(super) ascent_cache: FxHashMap<(yu_font::FaceId, u16), Option<i32>>,

    pub(super) decode_cache: FxHashMap<(Codec, u64), Rc<DecodedDisplay>>,

    pub(super) load_ms: Option<u128>,

    pub compose_cache: BTreeMap<LayerId, ComposeCacheEntry>,

    pub(super) source_summary: Option<String>,

    pub(super) force_font: Option<String>,

    pub(super) default_font: Option<String>,

    pub(super) catalog_cache: Option<Vec<Vec<u8>>>,

    pub catalog_faces: Option<Vec<yu_font::FaceId>>,

    pub(super) tunnel: Option<TunnelTable>,

    pub(super) transform: Option<Arc<TextTransform>>,

    pub(super) cache_bytes: u64,

    pub(super) base_cache: BTreeMap<(LayerId, u64), BaseCacheEntry>,
    pub(super) base_cache_bytes: u64,

    pub(super) base_cache_enabled: bool,

    pub(super) tuning: RenderTuning,

    pub(super) host_font_bytes: Vec<Vec<u8>>,

    pub(super) cache_clock: u64,

    pub(super) frame_stats: ComposeFrameStats,
}

impl Default for TextComposer {
    fn default() -> Self {
        Self::new()
    }
}

impl TextComposer {
    #[must_use]
    pub fn new() -> Self {
        Self::with_tuning(RenderTuning::default())
    }
    pub fn compose_layer_refs(
        &mut self,
        base: &Texture,
        draws: &[&TextDraw],
        layout: Option<&TextLayoutFrame>,
    ) -> (Option<Texture>, TextPaintStats) {
        self.compose_layer_refs_assets(base, draws, layout, &BTreeMap::new())
    }
    pub fn compose_layer_refs_assets(
        &mut self,
        base: &Texture,
        draws: &[&TextDraw],
        layout: Option<&TextLayoutFrame>,
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
    ) -> (Option<Texture>, TextPaintStats) {
        if draws.is_empty() && layout.is_none() {
            return (None, TextPaintStats::default());
        }
        let mut out = base.clone();
        let mut stats =
            self.paint_draw_refs_assets(&mut out.rgba, out.width, out.height, draws, images);
        if let Some(layout) = layout {
            stats.merge(self.paint_layout(&mut out.rgba, out.width, out.height, layout));
        }
        (Some(out), stats)
    }
    pub fn compose_layer_cached(
        &mut self,
        layer: &LayerId,
        revision: u64,
        base_key: u64,
        base_dims: (u32, u32),
        draws: &[&TextDraw],
        layout: Option<&TextLayoutFrame>,
        resolve_base: impl FnOnce() -> Result<Rc<Texture>, String>,
    ) -> Result<(Option<ComposedLayer>, TextPaintStats), String> {
        self.compose_layer_cached_assets(
            layer,
            revision,
            base_key,
            base_dims,
            draws,
            layout,
            &BTreeMap::new(),
            resolve_base,
        )
    }
    #[allow(clippy::too_many_arguments)]
    pub fn compose_layer_cached_assets(
        &mut self,
        layer: &LayerId,
        revision: u64,
        base_key: u64,
        base_dims: (u32, u32),
        draws: &[&TextDraw],
        layout: Option<&TextLayoutFrame>,
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
        resolve_base: impl FnOnce() -> Result<Rc<Texture>, String>,
    ) -> Result<(Option<ComposedLayer>, TextPaintStats), String> {
        if layout.is_some() && !draws.is_empty() {
            self.forget_compose_cache(layer);
            let base = resolve_base()?;
            let (texture, stats) = self.compose_layer_refs_assets(&base, draws, layout, images);
            let composed = texture.map(|texture| ComposedLayer {
                hash: content_hash_rgba(texture.width, texture.height, &texture.rgba),
                texture: Rc::new(texture),
                dirty: None,
                prev_hash: None,
            });
            return Ok((composed, stats));
        }
        if let Some(layout) = layout {
            let visible = layout.glyphs.len();
            let header = layout_header(layout);

            if let Some(hit) = self.compose_cache.remove(layer) {
                let dims_ok = hit.base_key == base_key
                    && hit.texture.width == base_dims.0
                    && hit.texture.height == base_dims.1;
                let baked_visible = match (&hit.kind, dims_ok) {
                    (
                        CachedKind::Layout {
                            header: cached_header,
                            prefix,
                            visible: baked,
                            ..
                        },
                        true,
                    ) if *cached_header == header
                        && visible >= *baked
                        && layout.glyphs.len() >= *baked
                        && layout_prefix(layout, *baked) == *prefix =>
                    {
                        Some(*baked)
                    }
                    _ => None,
                };
                match baked_visible {
                    Some(baked) if visible == baked => {
                        let mut hit = hit;
                        self.cache_clock += 1;
                        hit.last_use = self.cache_clock;
                        let CachedKind::Layout { stats, .. } = &hit.kind else {
                            unreachable!("baked_visible must come from Layout entries only");
                        };
                        let stats = stats.paint_stats(layout.chars);
                        self.frame_stats.hits += 1;
                        let composed = ComposedLayer {
                            texture: Rc::clone(&hit.texture),
                            hash: hit.hash,
                            dirty: None,
                            prev_hash: None,
                        };
                        self.compose_cache.insert(layer.clone(), hit);
                        return Ok((Some(composed), stats));
                    }
                    Some(baked) if visible > baked => {
                        self.frame_stats.incremental += 1;
                        let CachedKind::Layout {
                            stats: cached_stats,
                            ..
                        } = &hit.kind
                        else {
                            unreachable!("baked_visible must come from Layout entries only");
                        };
                        let mut stats = cached_stats.paint_stats(layout.chars);
                        let bytes_before = hit.bytes;
                        let mut texture = match Rc::try_unwrap(hit.texture) {
                            Ok(texture) => texture,
                            Err(rc) => (*rc).clone(),
                        };
                        let t0 = Instant::now();
                        let painted = self.paint_layout_range(
                            &mut texture.rgba,
                            texture.width,
                            texture.height,
                            layout,
                            None,
                            baked,
                            visible,
                        );
                        match painted {
                            Ok(tail) => {
                                stats.glyphs += tail.glyphs;
                                stats.missing += tail.missing;

                                stats.dirty = tail.dirty;
                                for d in tail.diags {
                                    stats.note(&d);
                                }
                                let paint_t = t0.elapsed();
                                let h0 = Instant::now();

                                let hash = incremental_identity(
                                    hit.hash,
                                    revision,
                                    visible as u64,
                                    base_key,
                                );
                                let hash_t = h0.elapsed();
                                self.frame_stats.paint_ms += paint_t.as_secs_f64() * 1e3;
                                self.frame_stats.hash_ms += hash_t.as_secs_f64() * 1e3;
                                let bytes = texture.rgba.len() as u64;
                                let texture = Rc::new(texture);
                                self.cache_bytes = self.cache_bytes + bytes - bytes_before;
                                self.cache_clock += 1;
                                self.compose_cache.insert(
                                    layer.clone(),
                                    ComposeCacheEntry {
                                        revision,
                                        base_key,
                                        texture: texture.clone(),
                                        kind: CachedKind::Layout {
                                            header,
                                            prefix: layout_prefix(layout, visible),
                                            visible,
                                            stats: LayoutStats::of(&stats),
                                        },
                                        hash,
                                        last_use: self.cache_clock,
                                        bytes,
                                    },
                                );
                                return Ok((
                                    Some(ComposedLayer {
                                        texture,
                                        hash,
                                        dirty: stats.dirty,
                                        prev_hash: Some(hit.hash),
                                    }),
                                    stats,
                                ));
                            }
                            Err(_) => {
                                self.cache_bytes = self.cache_bytes.saturating_sub(bytes_before);
                            }
                        }
                    }
                    Some(_) => {
                        self.cache_bytes = self.cache_bytes.saturating_sub(hit.bytes);
                    }
                    None => {
                        self.cache_bytes = self.cache_bytes.saturating_sub(hit.bytes);
                    }
                }
            }

            self.frame_stats.full_bakes += 1;
            let b0 = Instant::now();
            let r0 = Instant::now();
            let base = resolve_base()?;
            self.frame_stats.base_ms += r0.elapsed().as_secs_f64() * 1e3;
            let base = match Rc::try_unwrap(base) {
                Ok(texture) => texture,
                Err(rc) => (*rc).clone(),
            };
            let (texture, stats) = self.compose_layer_layout_owned(base, layout);
            let h0 = Instant::now();
            let hash = content_hash_rgba(texture.width, texture.height, &texture.rgba);
            let hash_t = h0.elapsed();
            let bake_t = b0.elapsed();
            self.frame_stats.bake_ms += bake_t.as_secs_f64() * 1e3;
            self.frame_stats.hash_ms += hash_t.as_secs_f64() * 1e3;
            if (texture.width, texture.height) > self.frame_stats.max_dims {
                self.frame_stats.max_dims = (texture.width, texture.height);
            }
            let bytes = texture.rgba.len() as u64;
            let texture = Rc::new(texture);
            self.cache_bytes += bytes;
            self.cache_clock += 1;
            self.compose_cache.insert(
                layer.clone(),
                ComposeCacheEntry {
                    revision,
                    base_key,
                    texture: texture.clone(),
                    kind: CachedKind::Layout {
                        header,
                        prefix: layout_prefix(layout, visible),
                        visible,
                        stats: LayoutStats::of(&stats),
                    },
                    hash,
                    last_use: self.cache_clock,
                    bytes,
                },
            );
            self.evict_compose_cache();
            return Ok((
                Some(ComposedLayer {
                    texture,
                    hash,
                    dirty: None,
                    prev_hash: None,
                }),
                stats,
            ));
        }
        if draws.is_empty() {
            return Ok((None, TextPaintStats::default()));
        }

        let image_missing = draws.iter().any(|draw| {
            draw.image
                .as_ref()
                .is_some_and(|image| !images.contains_key(&image.asset))
        });

        if let Some(hit) = self.compose_cache.get_mut(layer) {
            if matches!(hit.kind, CachedKind::Draws { .. })
                && hit.revision == revision
                && hit.base_key == base_key
                && hit.texture.width == base_dims.0
                && hit.texture.height == base_dims.1
            {
                self.cache_clock += 1;
                hit.last_use = self.cache_clock;
                self.frame_stats.hits += 1;
                let composed = ComposedLayer {
                    texture: hit.texture.clone(),
                    hash: hit.hash,
                    dirty: None,
                    prev_hash: None,
                };
                return Ok((Some(composed), TextPaintStats::default()));
            }
        }

        let cached = self.compose_cache.remove(layer);
        if let Some(hit) = cached {
            let extends = match &hit.kind {
                CachedKind::Draws { baked } => {
                    hit.base_key == base_key
                        && hit.texture.width == base_dims.0
                        && hit.texture.height == base_dims.1
                        && draws.len() > baked.len()
                        && draws[..baked.len()]
                            .iter()
                            .zip(baked)
                            .all(|(draw, key)| key.matches_draw(draw))
                }
                CachedKind::Layout { .. } => false,
            };
            if extends {
                self.frame_stats.incremental += 1;
                let t0 = Instant::now();
                let CachedKind::Draws { baked: old_baked } = hit.kind else {
                    unreachable!("extends only holds for Draws");
                };
                let baked_len = old_baked.len();
                let mut texture = match Rc::try_unwrap(hit.texture) {
                    Ok(texture) => texture,
                    Err(rc) => (*rc).clone(),
                };
                let stats = self.paint_draw_refs_assets(
                    &mut texture.rgba,
                    texture.width,
                    texture.height,
                    &draws[baked_len..],
                    images,
                );
                let paint_t = t0.elapsed();
                let h0 = Instant::now();

                let hash = incremental_identity(hit.hash, revision, draws.len() as u64, base_key);
                let hash_t = h0.elapsed();
                self.frame_stats.paint_ms += paint_t.as_secs_f64() * 1e3;
                self.frame_stats.hash_ms += hash_t.as_secs_f64() * 1e3;

                let mut baked = old_baked;
                baked.extend(draws[baked_len..].iter().map(|d| d.dedup_key()));
                let bytes = texture.rgba.len() as u64;
                let texture = Rc::new(texture);
                if image_missing {
                    self.cache_bytes = self.cache_bytes.saturating_sub(hit.bytes);
                    return Ok((
                        Some(ComposedLayer {
                            texture,
                            hash,
                            dirty: None,
                            prev_hash: None,
                        }),
                        stats,
                    ));
                }
                self.cache_bytes = self.cache_bytes + bytes - hit.bytes;
                self.cache_clock += 1;
                self.compose_cache.insert(
                    layer.clone(),
                    ComposeCacheEntry {
                        revision,
                        base_key,
                        texture: texture.clone(),
                        kind: CachedKind::Draws { baked },
                        hash,
                        last_use: self.cache_clock,
                        bytes,
                    },
                );
                return Ok((
                    Some(ComposedLayer {
                        texture,
                        hash,
                        dirty: stats.dirty,
                        prev_hash: Some(hit.hash),
                    }),
                    stats,
                ));
            }

            self.cache_bytes = self.cache_bytes.saturating_sub(hit.bytes);
        }
        self.frame_stats.full_bakes += 1;
        let b0 = Instant::now();
        let r0 = Instant::now();
        let base = resolve_base()?;
        self.frame_stats.base_ms += r0.elapsed().as_secs_f64() * 1e3;
        let (out, stats) = self.compose_layer_refs_assets(&base, draws, None, images);
        let Some(texture) = out else {
            return Ok((None, stats));
        };
        let h0 = Instant::now();
        let hash = content_hash_rgba(texture.width, texture.height, &texture.rgba);
        let hash_t = h0.elapsed();
        let bake_t = b0.elapsed();
        self.frame_stats.bake_ms += bake_t.as_secs_f64() * 1e3;
        self.frame_stats.hash_ms += hash_t.as_secs_f64() * 1e3;
        if (texture.width, texture.height) > self.frame_stats.max_dims {
            self.frame_stats.max_dims = (texture.width, texture.height);
        }
        let bytes = texture.rgba.len() as u64;
        let texture = Rc::new(texture);
        if image_missing {
            return Ok((
                Some(ComposedLayer {
                    texture,
                    hash,
                    dirty: None,
                    prev_hash: None,
                }),
                stats,
            ));
        }
        self.cache_bytes += bytes;
        self.cache_clock += 1;
        self.compose_cache.insert(
            layer.clone(),
            ComposeCacheEntry {
                revision,
                base_key,
                texture: texture.clone(),
                kind: CachedKind::Draws {
                    baked: draws.iter().map(|d| d.dedup_key()).collect(),
                },
                hash,
                last_use: self.cache_clock,
                bytes,
            },
        );
        self.evict_compose_cache();
        Ok((
            Some(ComposedLayer {
                texture,
                hash,
                dirty: None,
                prev_hash: None,
            }),
            stats,
        ))
    }
    pub(super) fn evict_compose_cache(&mut self) {
        while self.compose_cache.len() > COMPOSE_CACHE_MAX_ENTRIES
            || self.cache_bytes > COMPOSE_CACHE_BUDGET_BYTES
        {
            let mut victims: Vec<(u64, LayerId)> = self
                .compose_cache
                .iter()
                .map(|(id, entry)| (entry.last_use, id.clone()))
                .collect();
            if victims.is_empty() {
                break;
            }
            victims.sort_unstable_by_key(|(last_use, _)| *last_use);
            let drop_n = (victims.len() / 8).max(1);
            for (_, id) in victims.into_iter().take(drop_n) {
                if let Some(entry) = self.compose_cache.remove(&id) {
                    self.cache_bytes = self.cache_bytes.saturating_sub(entry.bytes);
                }
            }
        }
    }
    pub fn begin_frame_stats(&mut self) {
        self.frame_stats = ComposeFrameStats::default();
    }
    #[must_use]
    pub fn take_frame_stats(&mut self) -> ComposeFrameStats {
        std::mem::replace(&mut self.frame_stats, ComposeFrameStats::default())
    }
    pub fn forget_compose_cache(&mut self, layer: &LayerId) {
        if let Some(entry) = self.compose_cache.remove(layer) {
            self.cache_bytes = self.cache_bytes.saturating_sub(entry.bytes);
        }
        self.base_cache.retain(|(id, _), _| id != layer);
        self.base_cache_bytes = self.base_cache.values().map(|e| e.bytes).sum();
    }
    pub fn set_base_cache_enabled(&mut self, on: bool) {
        self.base_cache_enabled = on;
    }
    pub fn cached_base(&mut self, layer: &LayerId, base_hash: u64) -> Option<Rc<Texture>> {
        if !self.base_cache_enabled {
            return None;
        }
        let key = (layer.clone(), base_hash);
        let entry = self.base_cache.get_mut(&key)?;
        self.cache_clock += 1;
        entry.last_use = self.cache_clock;
        self.frame_stats.base_cache_hits += 1;
        Some(Rc::clone(&entry.texture))
    }
    pub fn store_base(&mut self, layer: &LayerId, base_hash: u64, texture: Rc<Texture>) {
        if !self.base_cache_enabled {
            return;
        }
        let bytes = texture.rgba.len() as u64;
        let key = (layer.clone(), base_hash);
        if let Some(old) = self.base_cache.remove(&key) {
            self.base_cache_bytes = self.base_cache_bytes.saturating_sub(old.bytes);
        }
        if bytes > BASE_CACHE_BUDGET_BYTES {
            return;
        }
        while self.base_cache_bytes + bytes > BASE_CACHE_BUDGET_BYTES
            || self.base_cache.len() >= BASE_CACHE_MAX_ENTRIES
        {
            let victim = self
                .base_cache
                .iter()
                .min_by_key(|(_, entry)| entry.last_use)
                .map(|(key, _)| key.clone());
            let Some(victim) = victim else {
                break;
            };
            if let Some(old) = self.base_cache.remove(&victim) {
                self.base_cache_bytes = self.base_cache_bytes.saturating_sub(old.bytes);
            }
        }
        self.frame_stats.base_cache_stores += 1;
        self.cache_clock += 1;
        self.base_cache.insert(
            key,
            BaseCacheEntry {
                texture,
                last_use: self.cache_clock,
                bytes,
            },
        );
        self.base_cache_bytes += bytes;
    }
}
