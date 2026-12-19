mod defer_force;
mod defer_plan;
use defer_force::sync_layers_and_force_materialize;
use defer_plan::prepare_deferred_targets;
mod offscreen_ops;
mod phases;
mod screen_ops;
mod texture_ops;
use offscreen_ops::plan_offscreen_pass_ops;
use phases::build_frame_phases;
use screen_ops::plan_screen_pass_ops;
use texture_ops::plan_texture_pass_ops;
mod reads;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;
use std::sync::Arc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::PassTarget;
use yu_gfx::TextureRef;

use crate::core::RenderPhases;
use crate::core::RenderReport;
use crate::core::Surface;
use crate::core::TextComposer;
use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::passes::FramePlan;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::PlanReads;
use crate::wgpu::plan::SOURCE_TEXT_SUFFIX;
use crate::wgpu::plan::TextUploads;
use crate::wgpu::plan::merge::MergePatches;
use crate::wgpu::plan::merge::SnapshotDedupKey;
use crate::wgpu::plan::merge::dead_full_writes;
use crate::wgpu::plan::text::apply_text;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
use crate::wgpu::textures::Vertex;
#[allow(clippy::too_many_arguments)]
pub(in crate::wgpu) fn plan(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    reads: &PlanReads,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    targets: &mut TargetSet,
    surfaces: &mut LayerSurfaces,
    text_uploads: &mut TextUploads,
    source_text_uploads: &mut TextUploads,
    backbuffer: Option<&Surface>,
    backbuffer_gpu: &mut Option<(u64, u64)>,
    screen_surface: Option<&TexRef>,
    text: &mut TextComposer,
    text_gpu: &mut Option<crate::wgpu::text_gpu::TextGpuRenderer>,
    force_bilinear_scale: bool,
    tuning: crate::core::RenderTuning,
) -> Result<(FramePlan, RenderReport, RenderPhases), Diag> {
    let started = std::time::Instant::now();
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut passes = Vec::new();
    let plan_layers: &[Arc<Layer>] = frame.active_layers.as_deref().unwrap_or(frame.layers.as_slice());
    let live_ids: rustc_hash::FxHashSet<&LayerId> = frame.layers.iter().map(|layer| &layer.id).collect();
    {
        targets.prune_composites(&live_ids, pipelines);
        let mut live_offscreen: BTreeSet<LayerId> = frame
            .passes
            .iter()
            .filter_map(|pass| match &pass.target {
                PassTarget::Offscreen(id) => Some(id.clone()),
                _ => None,
            })
            .collect();
        for layer in &frame.layers {
            if let TextureRef::Offscreen(id) = &layer.texture {
                live_offscreen.insert(id.clone());
            }
        }
        targets.prune_offscreen(&live_offscreen, pipelines);
    }
    for id in source_text_uploads.retain_derived(&live_ids, SOURCE_TEXT_SUFFIX) {
        gpu.remove(id, pipelines);
    }
    for id in text_uploads.retain(&live_ids) {
        gpu.remove(id, pipelines);
    }
    let timing = tuning.render_timing;
    let trace_geometry = tuning.render_trace_geometry;
    let mut acc = Accum::new(frame);
    let mut aux: Vec<wgpu::BindGroup> = Vec::new();
    let mut views: BTreeMap<u64, wgpu::TextureView> = BTreeMap::new();
    let mut textures_map: BTreeMap<u64, wgpu::Texture> = BTreeMap::new();
    let mut keepalive: BTreeMap<u64, Rc<TexRef>> = BTreeMap::new();
    let mut bases: BTreeMap<(LayerId, u64), Rc<TexRef>> = BTreeMap::new();
    let mut contents: Contents = Contents::new();
    let mut chain_index: BTreeMap<LayerId, usize> = BTreeMap::new();
    let mut transition_bind_groups: Vec<wgpu::BindGroup> = Vec::new();
    let mut transition_buffers: Vec<wgpu::Buffer> = Vec::new();
    let force_materialize =
        sync_layers_and_force_materialize(&mut chain_index, &mut contents, frame, plan_layers, surfaces, targets);
    let layer_index: HashMap<&LayerId, &Layer> = plan_layers.iter().map(|layer| (&layer.id, layer.as_ref())).collect();
    prepare_deferred_targets(
        &mut aux,
        &mut contents,
        ctx,
        &mut keepalive,
        &layer_index,
        &mut passes,
        pipelines,
        reads,
        surfaces,
        targets,
        &mut textures_map,
        &mut transition_bind_groups,
        &mut transition_buffers,
        &mut vertices,
        &mut views,
    )?;
    let dead_writes = dead_full_writes(frame);
    let mut snapshot_dedup: BTreeMap<SnapshotDedupKey, Rc<TexRef>> = BTreeMap::new();
    let mut merge_patches = MergePatches::for_frame(frame);
    let mut image_ops = 0;
    let mut copy_ops = 0;
    let mut copy_time = std::time::Duration::ZERO;
    let mark_ops = started.elapsed();
    plan_texture_pass_ops(
        &mut acc,
        &mut aux,
        backbuffer,
        backbuffer_gpu,
        &mut bases,
        &mut chain_index,
        &mut contents,
        &mut copy_ops,
        &mut copy_time,
        ctx,
        &dead_writes,
        force_bilinear_scale,
        &force_materialize,
        frame,
        gpu,
        &mut image_ops,
        &mut keepalive,
        &layer_index,
        &mut merge_patches,
        &mut passes,
        pipelines,
        reads,
        screen_surface,
        &mut snapshot_dedup,
        source_text_uploads,
        surfaces,
        targets,
        text,
        textures,
        &mut textures_map,
        &timing,
        &mut transition_bind_groups,
        &mut transition_buffers,
        tuning,
        &mut vertices,
        &mut views,
    );
    let t_ops = started.elapsed() - mark_ops;
    let mark_text = started.elapsed();
    text.begin_frame_stats();
    if let Some(gpu_text) = text_gpu.as_mut() {
        gpu_text.begin_frame();
    }
    let mut text_jobs: Vec<crate::wgpu::text_gpu::TextGpuJob> = Vec::new();
    let (text_cpu_base_us, text_cpu_info, text_gpu_stats) = apply_text(
        ctx,
        frame,
        &layer_index,
        textures,
        gpu,
        pipelines,
        surfaces,
        &mut contents,
        &mut bases,
        text_uploads,
        text,
        &mut acc,
        targets,
        text_gpu,
        &mut text_jobs,
        tuning,
    );
    let text_stats = text.take_frame_stats();
    let mark_text_done = started.elapsed();
    plan_offscreen_pass_ops(
        &mut acc,
        &mut bases,
        &contents,
        ctx,
        frame,
        gpu,
        &layer_index,
        &mut passes,
        pipelines,
        targets,
        textures,
        &trace_geometry,
        &mut transition_bind_groups,
        &mut transition_buffers,
        &mut vertices,
        &views,
    )?;
    plan_screen_pass_ops(
        &mut acc,
        &mut bases,
        &contents,
        ctx,
        frame,
        gpu,
        &layer_index,
        &mut passes,
        pipelines,
        targets,
        textures,
        &trace_geometry,
        &mut transition_bind_groups,
        &mut transition_buffers,
        &mut vertices,
        &mut views,
    )?;
    let t_text = mark_text_done - mark_text;
    surfaces.retain_failed_image_prefixes(&acc.failed_targets);
    drop(merge_patches);
    surfaces.end_frame(&live_ids);
    drop(keepalive);
    let missing_assets = textures.issues();
    let total = started.elapsed();
    let stats = surfaces.stats();
    let phases = build_frame_phases(
        copy_ops,
        copy_time,
        image_ops,
        &stats,
        t_ops,
        t_text,
        text_cpu_base_us,
        &text_cpu_info,
        &text_gpu_stats,
        &text_stats,
        timing,
        total,
        &textures,
    );
    if timing {
        log::trace!(
            target : "yu-render",
            "[rt] frame={} plan={:.2}ms ops={:.2}ms text={:.2}ms layers={} passes={} ops={}/{} surfaces={} bytes={}MB",
            frame.frame, total.as_secs_f64() * 1e3, t_ops.as_secs_f64() * 1e3, t_text
            .as_secs_f64() * 1e3, frame.layers.len(), acc.passes, acc.ops_drawn, acc
            .ops_total, stats.live_surfaces, stats.live_bytes / (1024 * 1024),
        );
    }
    Ok((
        FramePlan {
            passes,
            vertices,
            transition_bind_groups,
            transition_buffers,
            aux_bind_groups: aux,
            views,
            textures: textures_map,
            text_jobs,
        },
        acc.finish(missing_assets),
        phases,
    ))
}
pub(in crate::wgpu) use reads::plan_reads;
