use std::rc::Rc;

use yu_gfx::LayerId;
use yu_gfx::TextDraw;
use yu_gfx::TextLayoutFrame;

use crate::core::TextComposer;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::passes::merge_text_stats;
use crate::wgpu::plan::TextGpuStats;
use crate::wgpu::plan::image::finish_content;
use crate::wgpu::plan::text_gpu_identity;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
pub(super) fn try_gpu_text_layer(
    acc: &mut Accum,
    base_key: &u64,
    contents: &mut Contents,
    ctx: &GpuContext,
    dims: &(u32, u32),
    draws: &[&TextDraw],
    gpu_stats: &mut TextGpuStats,
    has_image_glyph: &bool,
    id: &LayerId,
    layout: &Option<&TextLayoutFrame>,
    raw: &Content,
    revision: &u64,
    signature: &u64,
    surfaces: &mut LayerSurfaces,
    text: &mut TextComposer,
    text_gpu: &mut Option<crate::wgpu::text_gpu::TextGpuRenderer>,
    text_jobs: &mut Vec<crate::wgpu::text_gpu::TextGpuJob>,
    tuning: &crate::core::RenderTuning,
) -> Option<()> {
    if let Some(gpu_text) = text_gpu.as_mut() {
        if !has_image_glyph && layout.is_none() && raw.is_identity() && !draws.is_empty() {
            let mut placements: Vec<crate::core::GlyphPlacement> = Vec::new();
            let mut collected = true;
            let mut gpu_glyphs = 0u32;
            let mut gpu_missing = 0usize;
            for draw in draws {
                match text.collect_glyphs_skipping_missing(draw) {
                    Ok((mut items, missing)) => {
                        gpu_missing = gpu_missing.saturating_add(missing);
                        let passes = draw.composite_passes().max(1) as usize;
                        gpu_glyphs = gpu_glyphs.saturating_add((items.len() / passes) as u32);
                        placements.append(&mut items);
                    }
                    Err(reason) => {
                        if tuning.text_gpu_debug {
                            log::warn!(
                                target : "yu-render",
                                "[text-gpu] collect failed layer={} err={reason} \
                                     bytes={} set={:?} bno={:?} font_no={:?}",
                                id.display(), String::from_utf8_lossy(& draw.bytes), draw
                                .set, draw.bno, draw.style.font_no
                            );
                        }
                        collected = false;
                        break;
                    }
                }
            }
            if gpu_missing > 0 {
                merge_text_stats(
                    acc,
                    crate::core::TextPaintStats {
                        missing: gpu_missing,
                        ..crate::core::TextPaintStats::default()
                    },
                );
            }
            if collected && !placements.is_empty() {
                let identity = text_gpu_identity(*revision, *signature, raw.hash, *base_key);
                if let Some(target) = gpu_text.cached(&id, identity) {
                    merge_text_stats(
                        acc,
                        crate::core::TextPaintStats {
                            draws: draws.len(),
                            glyphs: gpu_glyphs as usize,
                            ..crate::core::TextPaintStats::default()
                        },
                    );
                    gpu_stats.cached += 1;
                    let content = finish_content(surfaces, target, dims.0, dims.1, raw.display, Some(raw.bilinear));
                    surfaces.set_text_content(&id, content.clone(), raw.clone());
                    surfaces.note_text_baked(&id, *revision, *signature, raw.hash);
                    contents.insert(id.clone(), content);
                    return None;
                }
                match gpu_text.build(ctx, surfaces, &id, identity, Rc::clone(&raw.tex), &placements) {
                    Ok((target, jobs)) => {
                        merge_text_stats(
                            acc,
                            crate::core::TextPaintStats {
                                draws: draws.len(),
                                glyphs: gpu_glyphs as usize,
                                ..crate::core::TextPaintStats::default()
                            },
                        );
                        gpu_stats.layers += 1;
                        for job in jobs {
                            gpu_stats.glyphs += u64::from(job.glyphs);
                            gpu_stats.draws += u64::from(job.draw_count);
                            text_jobs.push(job);
                        }
                        let content = finish_content(surfaces, target, dims.0, dims.1, raw.display, Some(raw.bilinear));
                        surfaces.set_text_content(&id, content.clone(), raw.clone());
                        surfaces.note_text_baked(&id, *revision, *signature, raw.hash);
                        contents.insert(id.clone(), content);
                        return None;
                    }
                    Err(reason) => {
                        if tuning.text_gpu_debug {
                            log::warn!(
                                target : "yu-render",
                                "[text-gpu] fallback layer={} reason={reason} \
                                     draws={} glyphs={} raw={}x{}",
                                id.display(), draws.len(), gpu_glyphs, raw.width, raw.height
                            );
                        }
                        gpu_stats.fallback += 1;
                    }
                }
            } else {
                if tuning.text_gpu_debug {
                    let why = if *has_image_glyph {
                        "image_glyph"
                    } else if layout.is_some() {
                        "layout"
                    } else if !raw.is_identity() {
                        "raw_not_identity"
                    } else if draws.is_empty() {
                        "no_draws"
                    } else if !collected {
                        "collect_failed"
                    } else {
                        "no_placements"
                    };
                    log::warn!(
                        target : "yu-render",
                        "[text-gpu] skip layer={} reason={why} \
                             draws={} glyphs={} raw={}x{}",
                        id.display(), draws.len(), gpu_glyphs, raw.width, raw.height
                    );
                }
                gpu_stats.fallback += 1;
            }
        }
    }
    Some(())
}
