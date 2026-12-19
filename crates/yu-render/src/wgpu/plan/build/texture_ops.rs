use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

use wgpu::BindGroup;
use wgpu::Buffer;
use wgpu::Texture;
use wgpu::TextureView;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::PassTarget;

use crate::core::Surface;
use crate::core::TextComposer;
use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::PlanReads;
use crate::wgpu::plan::TextUploads;
use crate::wgpu::plan::copy::apply_copy;
use crate::wgpu::plan::merge::MergePatches;
use crate::wgpu::plan::merge::SnapshotDedupKey;
use crate::wgpu::plan::pixels::apply_image;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
use crate::wgpu::textures::Vertex;
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_texture_pass_ops(
    acc: &mut Accum,
    aux: &mut Vec<BindGroup>,
    backbuffer: Option<&Surface>,
    backbuffer_gpu: &mut Option<(u64, u64)>,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    chain_index: &mut BTreeMap<LayerId, usize>,
    contents: &mut Contents,
    copy_ops: &mut u64,
    copy_time: &mut Duration,
    ctx: &GpuContext,
    dead_writes: &BTreeSet<(LayerId, u64)>,
    force_bilinear_scale: bool,
    force_materialize: &BTreeSet<LayerId>,
    frame: &CompositorFrame,
    gpu: &mut TextureCache,
    image_ops: &mut u64,
    keepalive: &mut BTreeMap<u64, Rc<TexRef>>,
    layer_index: &HashMap<&LayerId, &Layer>,
    merge_patches: &mut MergePatches,
    passes: &mut Vec<PlannedPass>,
    pipelines: &mut PipelineCache,
    reads: &PlanReads,
    screen_surface: Option<&TexRef>,
    snapshot_dedup: &mut BTreeMap<SnapshotDedupKey, Rc<TexRef>>,
    source_text_uploads: &mut TextUploads,
    surfaces: &mut LayerSurfaces,
    targets: &mut TargetSet,
    text: &mut TextComposer,
    textures: &mut TextureStore,
    textures_map: &mut BTreeMap<u64, Texture>,
    timing: &bool,
    transition_bind_groups: &mut Vec<BindGroup>,
    transition_buffers: &mut Vec<Buffer>,
    tuning: crate::core::RenderTuning,
    vertices: &mut Vec<Vertex>,
    views: &mut BTreeMap<u64, TextureView>,
) -> () {
    for pass in &frame.passes {
        let PassTarget::Texture(pass_target) = &pass.target else {
            continue;
        };
        acc.passes += 1;
        for op in &pass.ops {
            match op {
                Op::Image(image) if op.status() == OpStatus::Executable => {
                    acc.ops_total += 1;
                    let mut writes = SurfaceWrites {
                        passes: &mut *passes,
                        vertices: &mut *vertices,
                        aux: &mut *aux,
                        transition: &mut *transition_bind_groups,
                        transition_buffers: &mut *transition_buffers,
                        views: &mut *views,
                        textures: &mut *textures_map,
                        keepalive: &mut *keepalive,
                    };
                    *image_ops += 1;
                    let result = apply_image(
                        ctx,
                        frame,
                        &layer_index,
                        textures,
                        gpu,
                        pipelines,
                        targets,
                        surfaces,
                        &mut *contents,
                        &mut *bases,
                        text,
                        source_text_uploads,
                        &mut *acc,
                        &mut writes,
                        &mut *merge_patches,
                        &mut *chain_index,
                        pass_target,
                        force_materialize.contains(pass_target),
                        image,
                        &dead_writes,
                        force_bilinear_scale,
                        tuning,
                    );
                    match result {
                        Ok(()) => acc.ops_drawn += 1,
                        Err(reason) => acc.skip(op, reason),
                    }
                }
                Op::Copy(copy) if op.status() == OpStatus::Executable => {
                    acc.ops_total += 1;
                    let mut writes = SurfaceWrites {
                        passes: &mut *passes,
                        vertices: &mut *vertices,
                        aux: &mut *aux,
                        transition: &mut *transition_bind_groups,
                        transition_buffers: &mut *transition_buffers,
                        views: &mut *views,
                        textures: &mut *textures_map,
                        keepalive: &mut *keepalive,
                    };
                    *copy_ops += 1;
                    let copy_start = timing.then(std::time::Instant::now);
                    let result = apply_copy(
                        ctx,
                        frame,
                        &layer_index,
                        textures,
                        gpu,
                        pipelines,
                        targets,
                        surfaces,
                        &mut *contents,
                        &mut *bases,
                        &mut writes,
                        backbuffer,
                        backbuffer_gpu,
                        screen_surface,
                        text,
                        &mut *acc,
                        pass_target,
                        copy,
                        reads,
                        &mut *snapshot_dedup,
                        tuning,
                    );
                    if let Some(start) = copy_start {
                        *copy_time += start.elapsed();
                    }
                    match result {
                        Ok(()) => acc.ops_drawn += 1,
                        Err(reason) => acc.skip(op, reason),
                    }
                }
                _ => {
                    acc.ops_total += 1;
                    let reason = match op.status() {
                        OpStatus::Unimplemented(why) => why.to_string(),
                        OpStatus::Executable => "texture_pass.not_executed".to_string(),
                    };
                    acc.skip(op, reason);
                }
            }
        }
    }
}
