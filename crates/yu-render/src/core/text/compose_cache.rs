use std::collections::BTreeMap;
use std::time::Instant;

use yu_gfx::LayerId;
use yu_gfx::TextDraw;
use yu_gfx::TextLayoutFrame;

use crate::core::text::COMPOSE_CACHE_BUDGET_BYTES;
use crate::core::text::COMPOSE_CACHE_MAX_ENTRIES;
use crate::core::text::CachedKind;
use crate::core::text::ComposeCacheEntry;
use crate::core::text::ComposedLayer;
use crate::core::text::Rc;
use crate::core::text::TextComposer;
use crate::core::text::TextPaintStats;
use crate::core::text::content_hash_rgba;
use crate::core::text::hash::incremental_identity;
use crate::core::texture::Texture;
impl TextComposer {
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
            return self.compose_layer_cached_layout(layer, revision, base_key, base_dims, layout, resolve_base);
        }
        self.compose_layer_cached_draws(layer, revision, base_key, base_dims, draws, images, resolve_base)
    }

    pub(crate) fn compose_layer_cached_draws(
        &mut self,
        layer: &LayerId,
        revision: u64,
        base_key: u64,
        base_dims: (u32, u32),
        draws: &[&TextDraw],
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
        resolve_base: impl FnOnce() -> Result<Rc<Texture>, String>,
    ) -> Result<(Option<ComposedLayer>, TextPaintStats), String> {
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
        while self.compose_cache.len() > COMPOSE_CACHE_MAX_ENTRIES || self.cache_bytes > COMPOSE_CACHE_BUDGET_BYTES {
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

    pub fn forget_compose_cache(&mut self, layer: &LayerId) {
        if let Some(entry) = self.compose_cache.remove(layer) {
            self.cache_bytes = self.cache_bytes.saturating_sub(entry.bytes);
        }
        self.base_cache.retain(|(id, _), _| id != layer);
        self.base_cache_bytes = self.base_cache.values().map(|e| e.bytes).sum();
    }

    pub fn clear_text_caches(&mut self) {
        self.compose_cache.clear();
        self.base_cache.clear();
        self.cache_bytes = 0;
        self.base_cache_bytes = 0;
    }
}
