use yu_gfx::LayerId;
use yu_gfx::TextDraw;
use yu_gfx::TextLayoutFrame;

use crate::core::TextComposer;
use crate::core::TextPaintStats;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::content::finish_content;
use crate::wgpu::frame::passes::Accum;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::merge_text_stats;
use crate::wgpu::frame::text_gpu_identity;
use crate::wgpu::pipelines::FilterKind;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;

pub(super) struct GpuTextLayerInput<'a> {
    pub(super) acc: &'a mut Accum,
    pub(super) base_key: &'a u64,
    pub(super) contents: &'a mut Contents,
    pub(super) ctx: &'a GpuContext,
    pub(super) dims: &'a (u32, u32),
    pub(super) draws: &'a [&'a TextDraw],
    pub(super) has_image_glyph: &'a bool,
    pub(super) id: &'a LayerId,
    pub(super) layout: &'a Option<&'a TextLayoutFrame>,
    pub(super) raw: &'a Content,
    pub(super) revision: &'a u64,
    pub(super) signature: &'a u64,
    pub(super) surfaces: &'a mut LayerSurfaces,
    pub(super) text: &'a mut TextComposer,
    pub(super) text_gpu: Option<&'a mut crate::wgpu::text_gpu::TextGpuRenderer>,
    pub(super) passes: &'a mut Vec<PlannedPass>,
    pub(super) vertices: &'a mut Vec<crate::wgpu::textures::Vertex>,
    pub(super) views: &'a mut rustc_hash::FxHashMap<u64, wgpu::TextureView>,
    pub(super) textures_map: &'a mut rustc_hash::FxHashMap<u64, wgpu::Texture>,
    pub(super) pipelines: &'a mut PipelineCache,
}

pub(super) fn try_gpu_text_layer(input: GpuTextLayerInput<'_>) -> Option<()> {
    let GpuTextLayerInput {
        acc,
        base_key,
        contents,
        ctx,
        dims,
        draws,
        has_image_glyph,
        id,
        layout,
        raw,
        revision,
        signature,
        surfaces,
        text,
        text_gpu,
        passes,
        vertices,
        views,
        textures_map,
        pipelines,
    } = input;
    let Some(gpu_text) = text_gpu else {
        return Some(());
    };
    if *has_image_glyph || (draws.is_empty() && layout.is_none()) {
        return Some(());
    }
    let mut placements = Vec::new();
    let mut missing = 0usize;
    let mut glyphs = 0usize;
    for draw in draws {
        match text.collect_glyphs_skipping_missing(draw) {
            Ok((mut items, skipped)) => {
                missing += skipped;
                let passes_per_glyph = draw.composite_passes().max(1) as usize;
                glyphs += items.len() / passes_per_glyph;
                placements.append(&mut items);
            }
            Err(_reason) => return Some(()),
        }
    }
    if let Some(layout) = *layout {
        match text.collect_layout_glyphs_skipping_missing(layout) {
            Ok((mut items, skipped)) => {
                missing += skipped;
                glyphs += items.len();
                placements.append(&mut items);
            }
            Err(_reason) => return Some(()),
        }
    }
    merge_text_stats(
        acc,
        TextPaintStats {
            draws: draws.len() + layout.map_or(0, |layout| layout.chars),
            glyphs,
            missing,
            ..TextPaintStats::default()
        },
    );
    placements.retain(|placement| {
        let fits = i64::from(placement.x) + i64::from(placement.image.width) <= i64::from(dims.0)
            && i64::from(placement.y) + i64::from(placement.image.height) <= i64::from(dims.1);
        !placement.image.is_empty() && fits
    });
    if placements.is_empty() {
        return Some(());
    }
    let identity = text_gpu_identity(*revision, *signature, raw.hash, *base_key);
    let cached = gpu_text.cached(id, identity);
    let target = match cached {
        Some(target) => target,
        None => {
            let base_filter = if raw.is_identity() {
                FilterKind::Point
            } else if raw.bilinear {
                FilterKind::Linear
            } else {
                FilterKind::Point
            };
            let built = gpu_text.build(
                ctx,
                pipelines,
                surfaces,
                crate::wgpu::text_gpu::TextLayerInput {
                    cache_key: Some((id, identity)),
                    base: raw.tex.share(),
                    base_uv: raw.uv,
                    base_filter,
                    width: dims.0,
                    height: dims.1,
                    placements: &placements,
                    vertices,
                },
            );
            let Ok((target, planned)) = built else {
                return Some(());
            };
            passes.push(planned);
            views.insert(target.id, target.view.clone());
            textures_map.insert(target.id, target.texture.clone());
            target
        }
    };
    let content = finish_content(surfaces, target, dims.0, dims.1, raw.display, Some(raw.bilinear));
    surfaces.set_text_content(
        id,
        content.shared(yu_gfx::HoldKind::LiveSurface),
        raw.shared(yu_gfx::HoldKind::LiveSurface),
    );
    surfaces.note_text_baked(id, *revision, *signature, raw.hash);
    contents.insert(id.clone(), content.shared(yu_gfx::HoldKind::LiveSurface));
    None
}
