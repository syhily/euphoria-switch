use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::Pixels;
use yu_gfx::TextDraw;
use yu_render::core::RenderReport;
use yu_render::core::text::LayerComposeInput;
use yu_render::core::text::text_images_for_draws;

use crate::soft::render::Snapshots;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::text::TextPaintStats;
use crate::soft::text::layer_base;
use crate::soft::text::layer_base_dims;
use crate::soft::text::text_base_key;
use crate::soft::texture::TextureStore;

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
    let override_rc = st
        .texture_overrides
        .get(&layer.id)
        .map(|pixels| pixels.share_as(yu_gfx::HoldKind::LiveSurface));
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
        Some(t) => Ok((t.get().width, t.get().height)),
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
                Some(t) => Ok(t.share_as(yu_gfx::HoldKind::LiveSurface)),
                None => layer_base(textures, snapshots, layer).map(Pixels::new),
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
