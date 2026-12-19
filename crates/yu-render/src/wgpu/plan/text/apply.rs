mod layer;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;

use layer::apply_text_for_layer;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;

use crate::core::TextComposer;
use crate::core::Texture;
use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::passes::merge_text_stats;
use crate::wgpu::passes::note_text_diag;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::CpuBaseInfo;
use crate::wgpu::plan::TextGpuStats;
use crate::wgpu::plan::TextUploads;
use crate::wgpu::plan::image::finish_content;
use crate::wgpu::plan::image::resolve_source;
use crate::wgpu::plan::text::asset_identity_base;
use crate::wgpu::plan::text::content_cpu;
use crate::wgpu::plan::text::signature::text_images_for_draws;
use crate::wgpu::plan::text::signature::text_signature;
use crate::wgpu::plan::text_gpu_identity;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
#[allow(clippy::too_many_arguments)]
pub(crate) fn apply_text(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    layers: &HashMap<&LayerId, &Layer>,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    surfaces: &mut LayerSurfaces,
    contents: &mut Contents,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    text_uploads: &mut TextUploads,
    text: &mut TextComposer,
    acc: &mut Accum,
    targets: &TargetSet,
    text_gpu: &mut Option<crate::wgpu::text_gpu::TextGpuRenderer>,
    text_jobs: &mut Vec<crate::wgpu::text_gpu::TextGpuJob>,
    tuning: crate::core::RenderTuning,
) -> (u64, CpuBaseInfo, TextGpuStats) {
    let mut cpu_base_us = 0u64;
    let mut cpu_info = CpuBaseInfo::default();
    let mut gpu_stats = TextGpuStats::default();
    let mut ids: BTreeSet<LayerId> = frame.text_draws.iter().map(|d| d.target.clone()).collect();
    if let Some(layout) = &frame.text_layout {
        if let Some(target) = &layout.target {
            ids.insert(target.clone());
        }
    }

    let mut draws_by_target: HashMap<&LayerId, Vec<&yu_gfx::TextDraw>> = HashMap::new();
    for draw in frame.text_draws.iter() {
        draws_by_target.entry(&draw.target).or_default().push(draw);
    }
    for id in ids {
        apply_text_for_layer(
            id,
            frame,
            layers,
            textures,
            gpu,
            pipelines,
            surfaces,
            contents,
            bases,
            text_uploads,
            text,
            acc,
            targets,
            text_gpu,
            text_jobs,
            tuning,
            &draws_by_target,
            ctx,
            &mut cpu_base_us,
            &mut cpu_info,
            &mut gpu_stats,
        );
    }

    (cpu_base_us, cpu_info, gpu_stats)
}
