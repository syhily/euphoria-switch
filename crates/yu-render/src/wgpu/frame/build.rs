mod offscreen_ops;
mod screen_ops;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

pub(crate) use offscreen_ops::plan_offscreen_pass_ops;
use screen_ops::plan_screen_pass_ops;
use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::core::RenderPhases;
use crate::core::RenderReport;
use crate::core::RenderTiming;
use crate::core::RenderTransfer;
use crate::core::TextComposer;
use crate::core::TextureStore;
use crate::wgpu::GpuResources;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::SOURCE_TEXT_SUFFIX;
use crate::wgpu::frame::TextUploads;
use crate::wgpu::frame::passes::Accum;
use crate::wgpu::frame::passes::FramePlan;
use crate::wgpu::frame::text::TextPassInput;
use crate::wgpu::frame::text::apply_text;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::GpuPixels;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::SurfaceStats;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
use crate::wgpu::textures::Vertex;

#[derive(Default)]
pub(crate) struct PlanScratch {
    keepalive: rustc_hash::FxHashMap<u64, GpuPixels>,
    bases: BTreeMap<(LayerId, u64), GpuPixels>,
    contents: Contents,
    chain_index: BTreeMap<LayerId, usize>,
}
pub(crate) struct PlanInput<'a> {
    pub(crate) gpu: &'a mut GpuResources,
    pub(crate) frame: &'a CompositorFrame,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) text_uploads: &'a mut TextUploads,
    pub(crate) source_text_uploads: &'a mut TextUploads,
    pub(crate) text: &'a mut TextComposer,
    pub(crate) text_gpu: Option<&'a mut crate::wgpu::text_gpu::TextGpuRenderer>,
    pub(crate) tuning: crate::core::RenderTuning,
    pub(crate) scratch: &'a mut PlanScratch,
    pub(crate) screen_content: crate::wgpu::frame::passes::ScreenContentInput<'a>,
}
pub(crate) struct PassOpsInput<'a> {
    pub(crate) acc: &'a mut Accum,
    pub(crate) bases: &'a mut BTreeMap<(LayerId, u64), GpuPixels>,
    pub(crate) contents: &'a Contents,
    pub(crate) ctx: &'a GpuContext,
    pub(crate) frame: &'a CompositorFrame,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) layer_index: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(crate) passes: &'a mut Vec<crate::wgpu::frame::passes::PlannedPass>,
    pub(crate) pipelines: &'a mut PipelineCache,
    pub(crate) targets: &'a mut TargetSet,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) vertices: &'a mut Vec<Vertex>,
    pub(crate) views: &'a mut rustc_hash::FxHashMap<u64, wgpu::TextureView>,
    pub(crate) exact_compute: bool,
    pub(crate) raster_simple: bool,
}
pub(crate) fn plan(input: PlanInput<'_>) -> Result<(FramePlan, RenderReport, RenderPhases), Diag> {
    let PlanInput {
        gpu,
        frame,
        textures,
        text_uploads,
        source_text_uploads,
        text,
        mut text_gpu,
        tuning,
        scratch,
        screen_content,
    } = input;
    let GpuResources {
        ctx,
        pipelines,
        gpu_textures: gpu,
        targets,
        surfaces,
    } = &mut *gpu;
    let started = std::time::Instant::now();
    let mut vertices: Vec<Vertex> = Vec::new();
    let mut passes = Vec::new();
    let plan_layers: &[Rc<Layer>] = frame.active_layers.as_deref().unwrap_or(frame.layers.as_slice());
    let live_ids: rustc_hash::FxHashSet<&LayerId> = frame.layers.iter().map(|layer| &layer.id).collect();
    {
        let mut live_offscreen: BTreeSet<LayerId> = frame
            .passes
            .iter()
            .filter_map(|pass| match &pass.target {
                yu_gfx::PassTarget::Offscreen(id) => Some(id.clone()),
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
    let mut acc = Accum::new(frame);
    let mut views: rustc_hash::FxHashMap<u64, wgpu::TextureView> = rustc_hash::FxHashMap::default();
    let mut textures_map: rustc_hash::FxHashMap<u64, wgpu::Texture> = rustc_hash::FxHashMap::default();
    let mut keepalive = std::mem::take(&mut scratch.keepalive);
    let mut bases = std::mem::take(&mut scratch.bases);
    let mut contents = std::mem::take(&mut scratch.contents);
    let mut chain_index = std::mem::take(&mut scratch.chain_index);
    sync_layers(&mut contents, plan_layers, surfaces, targets);
    let layer_index: HashMap<&LayerId, &Layer> = plan_layers.iter().map(|layer| (&layer.id, layer.as_ref())).collect();
    if let Some(gpu_text) = text_gpu.as_deref_mut() {
        gpu_text.begin_frame(pipelines);
    }
    apply_text(TextPassInput {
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
        passes: &mut passes,
        vertices: &mut vertices,
        views: &mut views,
        textures_map: &mut textures_map,
    });
    for planned in passes.iter() {
        if let Some(crate::wgpu::frame::passes::PlannedTarget::Surface(id)) = planned.target {
            gpu.bump(id);
        }
        for blit in &planned.blits {
            gpu.bump(blit.dest_id);
        }
        for paint in &planned.paints {
            gpu.bump(paint.target_id);
        }
        for id in planned
            .clear_targets
            .iter()
            .chain(planned.clear_colors.iter().map(|(id, _)| id))
        {
            gpu.bump(*id);
        }
    }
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
        vertices: &mut vertices,
        views: &mut views,
        exact_compute: tuning.exact_compute,
        raster_simple: tuning.raster_simple_layers,
    })?;
    plan_screen_pass_ops(
        PassOpsInput {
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
            vertices: &mut vertices,
            views: &mut views,
            exact_compute: tuning.exact_compute,
            raster_simple: tuning.raster_simple_layers,
        },
        screen_content,
    )?;
    surfaces.end_frame(&live_ids);
    keepalive.clear();
    bases.clear();
    contents.clear_all();
    chain_index.clear();
    scratch.keepalive = keepalive;
    scratch.bases = bases;
    scratch.contents = contents;
    scratch.chain_index = chain_index;
    let missing_assets = textures.issues();
    let total = started.elapsed();
    let stats = surfaces.stats();
    let phases = build_frame_phases(FramePhasesInput { stats: &stats, total });
    Ok((
        FramePlan {
            passes,
            vertices,
            views,
            textures: textures_map,
        },
        acc.finish(missing_assets),
        phases,
    ))
}
fn sync_layers(contents: &mut Contents, plan_layers: &[Rc<Layer>], surfaces: &mut LayerSurfaces, targets: &TargetSet) {
    for layer in plan_layers {
        let token = crate::wgpu::frame::text::base_token_of(targets, &layer.id, Some(layer), None);
        if surfaces.sync_base(&layer.id, token) {
            contents.remove(&layer.id);
            continue;
        }
        if let Some(raw) = surfaces.raw_content(&layer.id) {
            contents.insert(layer.id.clone(), raw);
            contents.set_base(&layer.id, layer.texture.clone());
        } else if let Some(content) = surfaces.content(&layer.id) {
            contents.insert(layer.id.clone(), content.shared(yu_gfx::HoldKind::LiveSurface));
            contents.set_base(&layer.id, layer.texture.clone());
        }
    }
}
pub(crate) struct FramePhasesInput<'a> {
    pub(crate) stats: &'a SurfaceStats,
    pub(crate) total: Duration,
}
pub(crate) fn build_frame_phases(input: FramePhasesInput<'_>) -> RenderPhases {
    RenderPhases {
        timing: RenderTiming {
            plan_us: input.total.as_micros() as u64,
            ..RenderTiming::default()
        },
        transfer: RenderTransfer::default(),
        surface_passes: input.stats.surface_passes,
        blits: input.stats.blits,
        ..RenderPhases::default()
    }
}
