use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::ImageOp;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::core::TextureStore;
use crate::soft::TextComposer;
use crate::wgpu::LayerSurfaces;
use crate::wgpu::PipelineCache;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::plan::SLOW_OP_TRACE_US;
use crate::wgpu::plan::SLOW_OP_WARN_US;
use crate::wgpu::plan::TextUploads;
use crate::wgpu::plan::base_token;
use crate::wgpu::plan::image::resolve_source;
use crate::wgpu::plan::merge::MergePatches;
use crate::wgpu::plan::text::image_signature;
use crate::wgpu::plan::text::source_with_texts;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_image(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    layers: &HashMap<&LayerId, &Layer>,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    targets: &mut TargetSet,
    surfaces: &mut LayerSurfaces,
    contents: &mut Contents,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    text: &mut TextComposer,
    source_text_uploads: &mut TextUploads,
    acc: &mut Accum,
    writes: &mut SurfaceWrites<'_>,
    merge_patches: &mut MergePatches,
    chain_index: &mut BTreeMap<LayerId, usize>,
    pass_target: &LayerId,
    force_materialize: bool,
    image: &ImageOp,
    dead_writes: &BTreeSet<(LayerId, u64)>,
    force_bilinear_scale: bool,
    tuning: crate::core::RenderTuning,
) -> Result<(), String> {
    let target = image.target.as_ref().unwrap_or(&image.source);
    if target != pass_target {
        return Err("gfx.imageop.target.mismatch".to_string());
    }

    let target_fallback = if target == &image.source {
        image.source_texture.as_ref()
    } else if layers.contains_key(target) {
        None
    } else {
        image.target_base.as_ref().map(|base| &base.texture)
    };
    let token = base_token(frame, targets, layers, target, target_fallback);
    if surfaces.sync_base(target, token) {
        contents.remove(target);
        chain_index.insert(target.clone(), 0);
    }

    {
        let mut sync = |id: &LayerId, fallback: Option<&TextureRef>| {
            let token = base_token(frame, targets, layers, id, fallback);
            if surfaces.sync_base(id, token) {
                contents.remove(id);
                chain_index.insert(id.clone(), 0);
            }
        };
        sync(&image.source, image.source_texture.as_ref());
        if let Some(source2) = &image.source2 {
            sync(source2, None);
        }
        if let Some(source3) = &image.source3 {
            sync(source3, None);
        }
    }
    let resolve_started = std::time::Instant::now();
    let source = resolve_source(
        ctx,
        frame,
        layers,
        textures,
        gpu,
        targets,
        surfaces,
        contents,
        bases,
        &image.source,
        image.source_texture.as_ref(),
        image.seq,
        if image.action.is_scale() {
            "gfx.copy.source.missing"
        } else {
            "gfx.copy.source.gone"
        },
    )?;
    let source = if image.texts.is_empty() {
        source
    } else {
        source_with_texts(
            ctx,
            frame,
            layers,
            textures,
            gpu,
            pipelines,
            targets,
            surfaces,
            contents,
            text,
            source_text_uploads,
            acc,
            &image.source,
            image.source_texture.as_ref(),
            source,
            &image.texts,
            image.texts_signature,
        )?
    };
    let source2 = match &image.source2 {
        Some(id) => Some(resolve_source(
            ctx,
            frame,
            layers,
            textures,
            gpu,
            targets,
            surfaces,
            contents,
            bases,
            id,
            None,
            image.seq,
            "gfx.copy.source.gone",
        )?),
        None => None,
    };
    let source3 = match &image.source3 {
        Some(id) => Some(resolve_source(
            ctx,
            frame,
            layers,
            textures,
            gpu,
            targets,
            surfaces,
            contents,
            bases,
            id,
            None,
            image.seq,
            "gfx.copy.source.gone",
        )?),
        None => None,
    };
    let resolve_us = resolve_started.elapsed().as_micros() as u64;

    let source_hash = if &image.source == target { token } else { source.hash };
    let source2_hash = match &image.source2 {
        Some(id) if id == target => token,
        _ => source2.as_ref().map_or(0, |content| content.hash),
    };
    let source3_hash = match &image.source3 {
        Some(id) if id == target => token,
        _ => source3.as_ref().map_or(0, |content| content.hash),
    };
    let signature = image_signature(image, source_hash, source2_hash, source3_hash);
    let index = *chain_index.entry(target.clone()).or_insert(0);

    if !force_materialize
        && surfaces
            .applied_at(target, index)
            .is_some_and(|(seq, sig)| seq == image.seq && sig == signature)
    {
        *chain_index.get_mut(target).expect("inserted above") += 1;
        surfaces.note_reused_layer();
        return Ok(());
    }

    if !force_materialize && dead_writes.contains(&(target.clone(), image.seq)) {
        if surfaces.applied_len(target) > index {
            surfaces.truncate_applied(target, index);
        }
        surfaces.push_applied(target, (image.seq, signature));
        *chain_index.get_mut(target).expect("inserted above") += 1;
        surfaces.stats_mut().dead_writes += 1;
        return Ok(());
    }
    if surfaces.applied_len(target) > index {
        surfaces.truncate_applied(target, 0);
        surfaces.clear_content(target);
        contents.remove(target);
        *chain_index.get_mut(target).expect("inserted above") = 0;
    }
    let source_dims = (source.width, source.height, source.tex.id);
    let cpu_before = surfaces.stats().cpu_fallbacks;
    let op_started = std::time::Instant::now();
    super::pixel_op::apply_image_pixels(
        ctx,
        frame,
        layers,
        textures,
        gpu,
        pipelines,
        targets,
        surfaces,
        contents,
        bases,
        writes,
        merge_patches,
        target,
        image,
        source,
        source2,
        source3,
        force_bilinear_scale,
    )?;
    let op_us = op_started.elapsed().as_micros() as u64;

    if op_us >= SLOW_OP_WARN_US || resolve_us >= SLOW_OP_WARN_US || (op_us >= SLOW_OP_TRACE_US && tuning.tick_split) {
        log::warn!(
            target: "yu-kernel",
            "[slowop] action={} target={} src={}x{} tex={} resolve={}us cpu_fb={} total={}us",
            image.action.name(),
            target.display(),
            source_dims.0,
            source_dims.1,
            source_dims.2,
            resolve_us,
            surfaces.stats().cpu_fallbacks.saturating_sub(cpu_before),
            op_us
        );
    }
    surfaces.push_applied(target, (image.seq, signature));
    *chain_index.get_mut(target).expect("inserted above") += 1;
    Ok(())
}
