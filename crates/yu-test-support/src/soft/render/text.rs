use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::TextDraw;
use yu_gfx::TextureRef;
use yu_gfx::error::code;
use yu_render::core::RenderReport;
use yu_render::core::Surface;
pub(super) use yu_render::core::test_support::text_images_for_draws;
use yu_render::core::text::LayerComposeInput;

use crate::soft::render::Snapshots;
use crate::soft::render::copy::compose_group;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::render::solid_fill_texture;
use crate::soft::text::TextPaintStats;
use crate::soft::text::layer_base;
use crate::soft::text::layer_base_dims;
use crate::soft::text::text_base_key;
use crate::soft::texture::Texture;
use crate::soft::texture::TextureStore;

pub(super) fn source_text_base_key(
    frame: &CompositorFrame,
    st: &RenderState,
    id: &LayerId,
    fallback: Option<&TextureRef>,
) -> u64 {
    let layer = frame.layers.iter().find(|layer| &layer.id == id);
    let texture = match (layer, fallback) {
        (Some(layer), Some(fallback)) if layer.texture != *fallback => Some(fallback),
        (Some(layer), _) => Some(&layer.texture),
        (None, fallback) => fallback,
    };
    let Some(texture) = texture else {
        return 0;
    };
    let override_hash = st
        .texture_overrides
        .get(id)
        .filter(|_| !st.text_override_ids.contains(id))
        .map(|texture| yu_render::core::text::texture_content_hash(texture))
        .or_else(|| {
            layer.and_then(|layer| layer.fill).map(|px| {
                let mut h = 0xcbf2_9ce4_8422_2325u64;
                for b in px {
                    h ^= u64::from(b);
                    h = h.wrapping_mul(0x100_0000_01b3);
                }
                h
            })
        });
    yu_render::core::text::text_base_key(texture, override_hash)
}

pub(super) fn compose_source_texts(
    textures: &mut TextureStore,
    st: &mut RenderState,
    source: &LayerId,
    base: Rc<Texture>,
    base_key: u64,
    texts: &[yu_gfx::TextDraw],
    texts_signature: u64,
) -> Result<Rc<Texture>, String> {
    let dims = (base.width, base.height);
    if dims.0 == 0 || dims.1 == 0 {
        return Err("text.layer_base: text.layer_size_unknown".to_string());
    }
    let draws: Vec<&yu_gfx::TextDraw> = texts.iter().collect();
    let images = text_images_for_draws(textures, &draws);
    let key = LayerId::new([source.as_bytes(), b"\0#t"].concat());
    let (composed, _stats) = st.text.compose_layer_cached_assets(
        &key,
        texts_signature,
        LayerComposeInput {
            base_key,
            base_dims: dims,
            draws: &draws,
            layout: None,
        },
        &images,
        || Ok::<_, String>(Rc::clone(&base)),
    )?;
    Ok(composed.map_or(base, |composed| composed.texture))
}

pub(super) fn layer_image_shared(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    id: &LayerId,
    st: &mut RenderState,
    fallback: Option<&TextureRef>,
) -> Result<crate::soft::render::SharedSourceImage, String> {
    let layer = frame.layers.iter().find(|layer| &layer.id == id);
    let replaced = matches!(
        (layer, fallback),
        (Some(layer), Some(fallback)) if layer.texture != *fallback
    );
    if (!replaced || matches!(fallback, Some(TextureRef::Snapshot(_))))
        && let Some(texture) = st
            .texture_overrides
            .get(id)
            .filter(|_| !st.text_override_ids.contains(id))
    {
        let provenance_ok = match fallback {
            Some(fallback) => st.override_bases.get(id).is_none_or(|base| base == fallback),
            None => true,
        };
        if provenance_ok {
            return Ok(crate::soft::render::SharedSourceImage::Texture(Rc::clone(texture)));
        }
    }
    let texture = match (layer, fallback) {
        (Some(layer), Some(fallback)) if layer.texture != *fallback => fallback,
        (Some(layer), _) => &layer.texture,
        (None, Some(fallback)) => fallback,
        (None, None) => return Err(code::COPY_SOURCE_GONE.to_string()),
    };
    match texture {
        TextureRef::Asset(key) => textures
            .resolve_shared(key)
            .map(crate::soft::render::SharedSourceImage::Texture)
            .map_err(|diag| diag.code.to_string()),
        TextureRef::Movie { asset, frame } => textures
            .resolve_movie_shared(asset, *frame)
            .map(crate::soft::render::SharedSourceImage::Texture)
            .map_err(|diag| diag.code.to_string()),
        TextureRef::SolidBlack1x1 => Ok(crate::soft::render::SharedSourceImage::Texture(Rc::new(
            solid_fill_texture(layer.map(|l| l.as_ref())),
        ))),
        TextureRef::Snapshot(copy_id) => snapshots
            .get(copy_id)
            .map(|surface| crate::soft::render::SharedSourceImage::Surface(std::sync::Arc::clone(surface.resolve())))
            .ok_or_else(|| code::COPY_SNAPSHOT_MISSING.to_string()),
        TextureRef::Offscreen(group) => {
            if let Some(surface) = st.offscreens.get(group) {
                return Ok(crate::soft::render::SharedSourceImage::Surface(std::sync::Arc::clone(
                    surface,
                )));
            }
            compose_group(textures, snapshots, frame, group, st)
                .map(|surface| crate::soft::render::SharedSourceImage::Surface(std::sync::Arc::new(surface)))
        }
        TextureRef::None => Err("gfx.copy.source.texture_none".to_string()),
    }
}

pub(super) fn layer_surface(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    id: &LayerId,
    st: &mut RenderState,
    fallback: Option<&TextureRef>,
) -> Result<Surface, String> {
    let layer = frame.layers.iter().find(|layer| &layer.id == id);

    let replaced = matches!(
        (layer, fallback),
        (Some(layer), Some(fallback)) if layer.texture != *fallback
    );

    if (!replaced || matches!(fallback, Some(TextureRef::Snapshot(_))))
        && let Some(texture) = st
            .texture_overrides
            .get(id)
            .filter(|_| !st.text_override_ids.contains(id))
    {
        let provenance_ok = match fallback {
            Some(fallback) => st.override_bases.get(id).map_or(!replaced, |base| base == fallback),
            None => true,
        };
        if provenance_ok {
            return Ok(Surface::from_texture(texture));
        }
    }
    let texture = match (layer, fallback) {
        (Some(layer), Some(fallback)) if layer.texture != *fallback => fallback,
        (Some(layer), _) => &layer.texture,
        (None, Some(fallback)) => fallback,
        (None, None) => return Err(code::COPY_SOURCE_GONE.to_string()),
    };
    match texture {
        TextureRef::Asset(key) => textures
            .resolve(key)
            .map(Surface::from_texture)
            .map_err(|diag| diag.code.to_string()),
        TextureRef::Movie { asset, frame } => textures
            .resolve_movie(asset, *frame)
            .map(Surface::from_texture)
            .map_err(|diag| diag.code.to_string()),
        TextureRef::SolidBlack1x1 => Ok(Surface::from_texture(&solid_fill_texture(layer.map(|l| l.as_ref())))),
        TextureRef::Snapshot(copy_id) => snapshots
            .get(copy_id)
            .map(|surface| (**surface).clone())
            .ok_or_else(|| code::COPY_SNAPSHOT_MISSING.to_string()),
        TextureRef::Offscreen(group) => compose_group(textures, snapshots, frame, group, st),
        TextureRef::None => Err("gfx.copy.source.texture_none".to_string()),
    }
}

pub(super) fn apply_layer_text(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    layer: &Layer,
    st: &mut RenderState,
) {
    let draws: Vec<&TextDraw> = frame.text_draws.iter().filter(|d| d.target == layer.id).collect();
    let layout = frame
        .text_layout
        .as_ref()
        .filter(|l| l.target.as_ref() == Some(&layer.id));
    if draws.is_empty() && layout.is_none() {
        return;
    }
    if !layer.visible {
        return;
    }

    if !st.text_composed.insert(layer.id.clone()) {
        return;
    }

    let revision = frame.text_revisions.get(&layer.id).copied().unwrap_or(0);
    let override_rc = st.texture_overrides.get(&layer.id).cloned();
    let override_hash = override_rc.as_ref().map(|t| st.memo_texture_hash(t)).or_else(|| {
        layer.fill.map(|px| {
            let mut h = 0xcbf2_9ce4_8422_2325u64;
            for b in px {
                h ^= u64::from(b);
                h = h.wrapping_mul(0x100_0000_01b3);
            }
            h
        })
    });
    let base_key = text_base_key(&layer.texture, override_hash);
    let dims = match &override_rc {
        Some(t) => Ok((t.width, t.height)),
        None => layer_base_dims(textures, snapshots, layer),
    };
    let images = text_images_for_draws(textures, &draws);
    let composed = match dims {
        Ok(dims) => st.text.compose_layer_cached_assets(
            &layer.id,
            revision,
            LayerComposeInput {
                base_key,
                base_dims: dims,
                draws: &draws,
                layout,
            },
            &images,
            || match &override_rc {
                Some(t) => Ok(t.clone()),
                None => layer_base(textures, snapshots, layer).map(Rc::new),
            },
        ),
        Err(reason) => Err(reason),
    };
    let composed = match composed {
        Ok((composed, stats)) => {
            merge_text_stats(&mut st.report, stats);
            composed
        }
        Err(reason) => {
            let why = format!("text.layer_base: {reason}");
            if !st.report.text_diags.contains(&why) {
                st.report.text_diags.push(why);
                st.report.text_diags.sort();
            }
            return;
        }
    };
    if let Some(composed) = composed {
        st.texture_overrides.insert(layer.id.clone(), composed.texture);
        st.text_override_ids.insert(layer.id.clone());
    }
}

pub(super) fn merge_text_stats(report: &mut RenderReport, stats: TextPaintStats) {
    report.text_draws += stats.draws;
    report.text_glyphs += stats.glyphs;
    report.text_missing += stats.missing;
    for d in stats.diags {
        if !report.text_diags.contains(&d) {
            report.text_diags.push(d);
            report.text_diags.sort();
        }
    }
}
