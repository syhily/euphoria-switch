use yu_gfx::HoldKind;
use yu_gfx::LayerId;
use yu_gfx::Pixels;
use yu_gfx::TextLayoutFrame;

use crate::core::text::CachedKind;
use crate::core::text::ComposeCacheEntry;
use crate::core::text::ComposedLayer;
use crate::core::text::TextComposer;
use crate::core::text::TextPaintStats;
use crate::core::text::content_hash_rgba;
use crate::core::text::hash::incremental_identity;
use crate::core::text::hash::layout_header;
use crate::core::text::hash::layout_prefix;
use crate::core::text::layout_paint::LayoutPaintSpan;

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
    pub(crate) fn compose_layer_cached_layout<E>(
        &mut self,
        layer: &LayerId,
        revision: u64,
        base_key: u64,
        base_dims: (u32, u32),
        layout: &TextLayoutFrame,
        resolve_base: impl FnOnce() -> Result<Pixels, E>,
    ) -> Result<(Option<ComposedLayer>, TextPaintStats), E> {
        let visible = layout.glyphs.len();
        let header = layout_header(layout);

        if let Some(hit) = self.compose_cache.remove(layer) {
            let dims_ok = hit.base_key == base_key
                && hit.texture.get().width == base_dims.0
                && hit.texture.get().height == base_dims.1;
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
                    let composed = ComposedLayer {
                        texture: hit.texture.share_as(HoldKind::Cache),
                        hash: hit.hash,
                        dirty: None,
                        prev_hash: None,
                    };
                    self.compose_cache.insert(layer.clone(), hit);
                    return Ok((Some(composed), stats));
                }
                Some(baked) if visible > baked => {
                    let CachedKind::Layout {
                        stats: cached_stats, ..
                    } = &hit.kind
                    else {
                        unreachable!("baked_visible must come from Layout entries only");
                    };
                    let mut stats = cached_stats.paint_stats(layout.chars);
                    let bytes_before = hit.bytes;
                    let mut texture = match hit.texture.take_exclusive() {
                        Ok(texture) => texture,
                        Err(shared) => shared.get().clone(),
                    };
                    let painted = self.paint_layout_range(
                        &mut texture.rgba,
                        LayoutPaintSpan {
                            w: texture.width,
                            h: texture.height,
                            blend_override: None,
                            from: baked,
                            to: visible,
                        },
                        layout,
                    );
                    match painted {
                        Ok(tail) => {
                            stats.glyphs += tail.glyphs;
                            stats.missing += tail.missing;

                            stats.dirty = tail.dirty;
                            for d in tail.diags {
                                stats.note(&d);
                            }

                            let hash = incremental_identity(hit.hash, revision, visible as u64, base_key);
                            let bytes = texture.rgba.len() as u64;
                            let texture = Pixels::new_as(texture, HoldKind::Cache);
                            self.cache_bytes = self.cache_bytes + bytes - bytes_before;
                            self.cache_clock += 1;
                            self.compose_cache.insert(
                                layer.clone(),
                                ComposeCacheEntry {
                                    revision,
                                    base_key,
                                    texture: texture.share_as(HoldKind::Cache),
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
        let base = resolve_base()?;
        let base = base.take_exclusive().unwrap_or_else(|shared| shared.get().clone());
        let (texture, stats) = self.compose_layer_layout_owned(base, layout);
        let hash = content_hash_rgba(texture.width, texture.height, &texture.rgba);
        let bytes = texture.rgba.len() as u64;
        let texture = Pixels::new_as(texture, HoldKind::Cache);
        self.cache_bytes += bytes;
        self.cache_clock += 1;
        self.compose_cache.insert(
            layer.clone(),
            ComposeCacheEntry {
                revision,
                base_key,
                texture: texture.share_as(HoldKind::Cache),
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
}
