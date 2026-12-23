use std::collections::BTreeMap;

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

pub(crate) struct CachedDrawsInput<'p> {
    pub base_key: u64,
    pub base_dims: (u32, u32),
    pub draws: &'p [&'p TextDraw],
}

pub struct LayerComposeInput<'p> {
    pub base_key: u64,
    pub base_dims: (u32, u32),
    pub draws: &'p [&'p TextDraw],
    pub layout: Option<&'p TextLayoutFrame>,
}

impl TextComposer {
    pub fn compose_layer_cached_assets<E>(
        &mut self,
        layer: &LayerId,
        revision: u64,
        params: LayerComposeInput<'_>,
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
        resolve_base: impl FnOnce() -> Result<Rc<Texture>, E>,
    ) -> Result<(Option<ComposedLayer>, TextPaintStats), E> {
        let LayerComposeInput {
            base_key,
            base_dims,
            draws,
            layout,
        } = params;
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
        self.compose_layer_cached_draws(
            layer,
            revision,
            CachedDrawsInput {
                base_key,
                base_dims,
                draws,
            },
            images,
            resolve_base,
        )
    }

    pub(crate) fn compose_layer_cached_draws<E>(
        &mut self,
        layer: &LayerId,
        revision: u64,
        params: CachedDrawsInput<'_>,
        images: &BTreeMap<Vec<u8>, Rc<Texture>>,
        resolve_base: impl FnOnce() -> Result<Rc<Texture>, E>,
    ) -> Result<(Option<ComposedLayer>, TextPaintStats), E> {
        let CachedDrawsInput {
            base_key,
            base_dims,
            draws,
        } = params;
        if draws.is_empty() {
            return Ok((None, TextPaintStats::default()));
        }

        let image_missing = draws.iter().any(|draw| {
            draw.image
                .as_ref()
                .is_some_and(|image| !images.contains_key(&image.asset))
        });

        if let Some(hit) = self.compose_cache.get_mut(layer)
            && matches!(hit.kind, CachedKind::Draws { .. })
            && hit.revision == revision
            && hit.base_key == base_key
            && hit.texture.width == base_dims.0
            && hit.texture.height == base_dims.1
        {
            self.cache_clock += 1;
            hit.last_use = self.cache_clock;
            let composed = ComposedLayer {
                texture: hit.texture.clone(),
                hash: hit.hash,
                dirty: None,
                prev_hash: None,
            };
            return Ok((Some(composed), TextPaintStats::default()));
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

                let hash = incremental_identity(hit.hash, revision, draws.len() as u64, base_key);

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
        let base = resolve_base()?;
        let (out, stats) = self.compose_layer_refs_assets(&base, draws, None, images);
        let Some(texture) = out else {
            return Ok((None, stats));
        };
        let hash = content_hash_rgba(texture.width, texture.height, &texture.rgba);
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
        if self.compose_cache.len() <= COMPOSE_CACHE_MAX_ENTRIES && self.cache_bytes <= COMPOSE_CACHE_BUDGET_BYTES {
            return;
        }
        let mut ranked: Vec<(u64, LayerId)> = Vec::with_capacity(self.compose_cache.len());
        while self.compose_cache.len() > COMPOSE_CACHE_MAX_ENTRIES || self.cache_bytes > COMPOSE_CACHE_BUDGET_BYTES {
            ranked.clear();
            for (id, entry) in &self.compose_cache {
                ranked.push((entry.last_use, id.clone()));
            }
            if ranked.is_empty() {
                break;
            }
            let drop_n = (ranked.len() / 8).max(1);
            ranked.sort_unstable_by_key(|(last_use, _)| *last_use);
            for (_, id) in ranked.iter().take(drop_n) {
                if let Some(entry) = self.compose_cache.remove(id) {
                    self.cache_bytes = self.cache_bytes.saturating_sub(entry.bytes);
                }
            }
        }
    }

    pub fn forget_compose_cache(&mut self, layer: &LayerId) {
        if let Some(entry) = self.compose_cache.remove(layer) {
            self.cache_bytes = self.cache_bytes.saturating_sub(entry.bytes);
        }
        #[cfg(feature = "backend-wgpu")]
        {
            let mut removed_bytes = 0u64;
            self.base_cache.retain(|(id, _), entry| {
                if id == layer {
                    removed_bytes += entry.bytes;
                    false
                } else {
                    true
                }
            });
            self.base_cache_bytes = self.base_cache_bytes.saturating_sub(removed_bytes);
        }
    }

    pub fn clear_text_caches(&mut self) {
        self.compose_cache.clear();
        self.cache_bytes = 0;
        #[cfg(feature = "backend-wgpu")]
        {
            self.base_cache.clear();
            self.base_cache_bytes = 0;
        }
    }
}
