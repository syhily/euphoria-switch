mod defer_force;
mod defer_plan;
use defer_force::sync_layers_and_force_materialize;
use defer_plan::prepare_deferred_targets;
mod offscreen_ops;
mod phases;
mod screen_ops;
mod texture_ops;
pub(crate) use offscreen_ops::plan_offscreen_pass_ops;
use phases::build_frame_phases;
use screen_ops::plan_screen_pass_ops;
use texture_ops::plan_texture_pass_ops;
mod reads;
use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;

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
use crate::wgpu::plan::text::TextPassInput;
use crate::wgpu::plan::text::apply_text;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
use crate::wgpu::textures::Vertex;
pub(crate) struct PlanInput<'a> {
    pub(crate) ctx: &'a GpuContext,
    pub(crate) frame: &'a CompositorFrame,
    pub(crate) reads: &'a PlanReads,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) pipelines: &'a mut PipelineCache,
    pub(crate) targets: &'a mut TargetSet,
    pub(crate) surfaces: &'a mut LayerSurfaces,
    pub(crate) text_uploads: &'a mut TextUploads,
    pub(crate) source_text_uploads: &'a mut TextUploads,
    pub(crate) backbuffer: Option<&'a Surface>,
    pub(crate) backbuffer_gpu: &'a mut Option<(u64, u64)>,
    pub(crate) screen_surface: Option<&'a TexRef>,
    pub(crate) text: &'a mut TextComposer,
    pub(crate) text_gpu: &'a mut Option<crate::wgpu::text_gpu::TextGpuRenderer>,
    pub(crate) force_bilinear_scale: bool,
    pub(crate) tuning: crate::core::RenderTuning,
}

pub(crate) struct PassOpsInput<'a> {
    pub(crate) acc: &'a mut Accum,
    pub(crate) bases: &'a mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    pub(crate) contents: &'a Contents,
    pub(crate) ctx: &'a GpuContext,
    pub(crate) frame: &'a CompositorFrame,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) layer_index: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(crate) passes: &'a mut Vec<crate::wgpu::passes::PlannedPass>,
    pub(crate) pipelines: &'a mut PipelineCache,
    pub(crate) targets: &'a mut TargetSet,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) trace_geometry: &'a bool,
    pub(crate) transition_bind_groups: &'a mut Vec<wgpu::BindGroup>,
    pub(crate) transition_buffers: &'a mut Vec<wgpu::Buffer>,
    pub(crate) vertices: &'a mut Vec<Vertex>,
    pub(crate) views: &'a mut BTreeMap<u64, wgpu::TextureView>,
}

pub(crate) fn plan(input: PlanInput<'_>) -> Result<(FramePlan, RenderReport, RenderPhases), Diag> {
    let PlanInput {
        ctx,
        frame,
        reads,
        textures,
        gpu,
        pipelines,
        targets,
        surfaces,
        text_uploads,
        source_text_uploads,
        backbuffer,
        backbuffer_gpu,
        screen_surface,
        text,
        text_gpu,
        force_bilinear_scale,
        tuning,
    } = input;
    let started = std::time::Instant::now();
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut passes = Vec::new();
    let plan_layers: &[Rc<Layer>] = frame.active_layers.as_deref().unwrap_or(frame.layers.as_slice());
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
    prepare_deferred_targets(defer_plan::DeferredTargetsInput {
        aux: &mut aux,
        contents: &mut contents,
        ctx,
        keepalive: &mut keepalive,
        layer_index: &layer_index,
        passes: &mut passes,
        pipelines,
        reads,
        surfaces,
        targets,
        textures_map: &mut textures_map,
        transition_bind_groups: &mut transition_bind_groups,
        transition_buffers: &mut transition_buffers,
        vertices: &mut vertices,
        views: &mut views,
    })?;
    let dead_writes = dead_full_writes(frame);
    let mut snapshot_dedup: BTreeMap<SnapshotDedupKey, Rc<TexRef>> = BTreeMap::new();
    let mut merge_patches = MergePatches::for_frame(frame);
    let mut image_ops = 0;
    let mut copy_ops = 0;
    let mut copy_time = std::time::Duration::ZERO;
    let mark_ops = started.elapsed();
    {
        let mut pass_writes = crate::wgpu::passes::SurfaceWrites {
            passes: &mut passes,
            vertices: &mut vertices,
            aux: &mut aux,
            transition: &mut transition_bind_groups,
            transition_buffers: &mut transition_buffers,
            views: &mut views,
            textures: &mut textures_map,
            keepalive: &mut keepalive,
        };
        plan_texture_pass_ops(
            &mut texture_ops::TexturePassEnv {
                acc: &mut acc,
                backbuffer,
                backbuffer_gpu,
                bases: &mut bases,
                chain_index: &mut chain_index,
                contents: &mut contents,
                copy_ops: &mut copy_ops,
                copy_time: &mut copy_time,
                ctx,
                dead_writes: &dead_writes,
                force_bilinear_scale,
                force_materialize: &force_materialize,
                frame,
                gpu,
                image_ops: &mut image_ops,
                layer_index: &layer_index,
                merge_patches: &mut merge_patches,
                pipelines,
                reads,
                screen_surface,
                snapshot_dedup: &mut snapshot_dedup,
                source_text_uploads,
                surfaces,
                targets,
                text,
                textures,
                timing,
                tuning,
            },
            &mut pass_writes,
        );
    }
    let t_ops = started.elapsed() - mark_ops;
    let mark_text = started.elapsed();
    text.begin_frame_stats();
    if let Some(gpu_text) = text_gpu.as_mut() {
        gpu_text.begin_frame();
    }
    let mut text_jobs: Vec<crate::wgpu::text_gpu::TextGpuJob> = Vec::new();
    let (text_cpu_base_us, text_cpu_info, text_gpu_stats) = apply_text(TextPassInput {
        ctx,
        frame,
        layers: &layer_index,
        textures,
        gpu,
        pipelines,
        surfaces,
        contents: &mut contents,
        bases: &mut bases,
        text_uploads,
        text,
        acc: &mut acc,
        targets,
        text_gpu,
        text_jobs: &mut text_jobs,
        tuning,
    });
    let text_stats = text.take_frame_stats();
    let mark_text_done = started.elapsed();
    plan_offscreen_pass_ops(PassOpsInput {
        acc: &mut acc,
        bases: &mut bases,
        contents: &contents,
        ctx,
        frame,
        gpu,
        layer_index: &layer_index,
        passes: &mut passes,
        pipelines,
        targets,
        textures,
        trace_geometry: &trace_geometry,
        transition_bind_groups: &mut transition_bind_groups,
        transition_buffers: &mut transition_buffers,
        vertices: &mut vertices,
        views: &mut views,
    })?;
    plan_screen_pass_ops(PassOpsInput {
        acc: &mut acc,
        bases: &mut bases,
        contents: &contents,
        ctx,
        frame,
        gpu,
        layer_index: &layer_index,
        passes: &mut passes,
        pipelines,
        targets,
        textures,
        trace_geometry: &trace_geometry,
        transition_bind_groups: &mut transition_bind_groups,
        transition_buffers: &mut transition_buffers,
        vertices: &mut vertices,
        views: &mut views,
    })?;
    let t_text = mark_text_done - mark_text;
    surfaces.retain_failed_image_prefixes(&acc.failed_targets);
    drop(merge_patches);
    surfaces.end_frame(&live_ids);
    drop(keepalive);
    let missing_assets = textures.issues();
    let total = started.elapsed();
    let stats = surfaces.stats();
    let phases = build_frame_phases(phases::FramePhasesInput {
        copy_ops,
        copy_time,
        image_ops,
        stats: &stats,
        t_ops,
        t_text,
        text_cpu_base_us,
        text_cpu_info: &text_cpu_info,
        text_gpu_stats: &text_gpu_stats,
        text_stats: &text_stats,
        timing,
        total,
        textures,
    });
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
pub(crate) use reads::plan_reads;
