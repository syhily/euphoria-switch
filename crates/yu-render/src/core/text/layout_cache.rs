use std::time::Instant;

use yu_gfx::LayerId;
use yu_gfx::TextLayoutFrame;

use crate::core::text::CachedKind;
use crate::core::text::ComposeCacheEntry;
use crate::core::text::ComposedLayer;
use crate::core::text::Rc;
use crate::core::text::TextComposer;
use crate::core::text::TextPaintStats;
use crate::core::text::content_hash_rgba;
use crate::core::text::hash::incremental_identity;
use crate::core::text::hash::layout_header;
use crate::core::text::hash::layout_prefix;
use crate::core::texture::Texture;
#[derive(Clone, Default)]
pub(in crate::core) struct LayoutStats {
    glyphs: usize,
    missing: usize,
    diags: Vec<String>,
}

impl LayoutStats {
    fn of(stats: &TextPaintStats) -> Self {
        Self {
            glyphs: stats.glyphs,
            missing: stats.missing,
            diags: stats
                .diags
                .iter()
                .filter(|d| !d.starts_with("text.font_init: "))
                .cloned()
                .collect(),
        }
    }

    fn paint_stats(&self, chars: usize) -> TextPaintStats {
        TextPaintStats {
            draws: chars,
            glyphs: self.glyphs,
            missing: self.missing,
            diags: self.diags.clone(),
            dirty: None,
        }
    }
}

impl TextComposer {
    pub(crate) fn compose_layer_cached_layout(
        &mut self,
        layer: &LayerId,
        revision: u64,
        base_key: u64,
        base_dims: (u32, u32),
        layout: &TextLayoutFrame,
        resolve_base: impl FnOnce() -> Result<Rc<Texture>, String>,
    ) -> Result<(Option<ComposedLayer>, TextPaintStats), String> {
        let visible = layout.glyphs.len();
        let header = layout_header(layout);

        if let Some(hit) = self.compose_cache.remove(layer) {
            let dims_ok =
                hit.base_key == base_key && hit.texture.width == base_dims.0 && hit.texture.height == base_dims.1;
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
                        stats: cached_stats, ..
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

                            let hash = incremental_identity(hit.hash, revision, visible as u64, base_key);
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
}
