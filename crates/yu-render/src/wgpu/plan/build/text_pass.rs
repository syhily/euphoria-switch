use std::collections::HashMap;
use std::time::Duration;

use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;

use crate::core::TextComposer;
use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::CpuBaseInfo;
use crate::wgpu::plan::TextGpuStats;
use crate::wgpu::plan::TextUploads;
use crate::wgpu::plan::text::apply_text;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) fn run_text_pass_plan(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    layer_index: &HashMap<&LayerId, &Layer>,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    surfaces: &mut LayerSurfaces,
    contents: &mut crate::wgpu::surfaces::Contents,
    bases: &mut std::collections::BTreeMap<(LayerId, u64), std::rc::Rc<crate::wgpu::surfaces::TexRef>>,
    text_uploads: &mut TextUploads,
    text: &mut TextComposer,
    text_gpu: &mut Option<crate::wgpu::text_gpu::TextGpuRenderer>,
    targets: &TargetSet,
    tuning: crate::core::RenderTuning,
    acc: &mut Accum,
    started: std::time::Instant,
) -> (
    Vec<crate::wgpu::text_gpu::TextGpuJob>,
    u64,
    CpuBaseInfo,
    TextGpuStats,
    crate::core::text::ComposeFrameStats,
    Duration,
) {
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

    (
        text_jobs,
        text_cpu_base_us,
        text_cpu_info,
        text_gpu_stats,
        text_stats,
        mark_text_done,
    )
}
