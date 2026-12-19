use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::collections::HashMap;
use std::rc::Rc;
use std::time::Duration;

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
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::PlanReads;
use crate::wgpu::plan::TextUploads;
use crate::wgpu::plan::copy::CopyInput;
use crate::wgpu::plan::copy::apply_copy;
use crate::wgpu::plan::merge::MergePatches;
use crate::wgpu::plan::merge::SnapshotDedupKey;
use crate::wgpu::plan::pixels::ImageApplyInput;
use crate::wgpu::plan::pixels::apply_image;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(crate) struct TexturePassEnv<'a> {
    pub(crate) acc: &'a mut Accum,
    pub(crate) backbuffer: Option<&'a Surface>,
    pub(crate) backbuffer_gpu: &'a mut Option<(u64, u64)>,
    pub(crate) bases: &'a mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    pub(crate) chain_index: &'a mut BTreeMap<LayerId, usize>,
    pub(crate) contents: &'a mut Contents,
    pub(crate) copy_ops: &'a mut u64,
    pub(crate) copy_time: &'a mut Duration,
    pub(crate) ctx: &'a GpuContext,
    pub(crate) dead_writes: &'a BTreeSet<(LayerId, u64)>,
    pub(crate) force_bilinear_scale: bool,
    pub(crate) force_materialize: &'a BTreeSet<LayerId>,
    pub(crate) frame: &'a CompositorFrame,
    pub(crate) gpu: &'a mut TextureCache,
    pub(crate) image_ops: &'a mut u64,
    pub(crate) layer_index: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(crate) merge_patches: &'a mut MergePatches,
    pub(crate) pipelines: &'a mut PipelineCache,
    pub(crate) reads: &'a PlanReads,
    pub(crate) screen_surface: Option<&'a TexRef>,
    pub(crate) snapshot_dedup: &'a mut BTreeMap<SnapshotDedupKey, Rc<TexRef>>,
    pub(crate) source_text_uploads: &'a mut TextUploads,
    pub(crate) surfaces: &'a mut LayerSurfaces,
    pub(crate) targets: &'a mut TargetSet,
    pub(crate) text: &'a mut TextComposer,
    pub(crate) textures: &'a mut TextureStore,
    pub(crate) timing: bool,
    pub(crate) tuning: crate::core::RenderTuning,
}

pub(crate) fn plan_texture_pass_ops(env: &mut TexturePassEnv<'_>, writes: &mut SurfaceWrites<'_>) {
    let TexturePassEnv {
        acc,
        backbuffer,
        backbuffer_gpu,
        bases,
        chain_index,
        contents,
        copy_ops,
        copy_time,
        ctx,
        dead_writes,
        force_bilinear_scale,
        force_materialize,
        frame,
        gpu,
        image_ops,
        layer_index,
        merge_patches,
        pipelines,
        reads,
        screen_surface,
        snapshot_dedup,
        source_text_uploads,
        surfaces,
        targets,
        text,
        textures,
        timing,
        tuning,
    } = env;
    for pass in &frame.passes {
        let PassTarget::Texture(pass_target) = &pass.target else {
            continue;
        };
        acc.passes += 1;
        for op in &pass.ops {
            match op {
                Op::Image(image) if op.status() == OpStatus::Executable => {
                    acc.ops_total += 1;
                    **image_ops += 1;
                    let result = apply_image(
                        ImageApplyInput {
                            ctx,
                            frame,
                            layers: layer_index,
                            textures,
                            gpu,
                            pipelines,
                            targets,
                            surfaces,
                            contents,
                            bases,
                            text,
                            source_text_uploads,
                            acc,
                            writes: &mut *writes,
                            merge_patches,
                            chain_index,
                            dead_writes,
                            force_bilinear_scale: *force_bilinear_scale,
                            tuning: *tuning,
                        },
                        pass_target,
                        force_materialize.contains(pass_target),
                        image,
                    );
                    match result {
                        Ok(()) => acc.ops_drawn += 1,
                        Err(reason) => acc.skip(op, reason),
                    }
                }
                Op::Copy(copy) if op.status() == OpStatus::Executable => {
                    acc.ops_total += 1;
                    **copy_ops += 1;
                    let copy_start = (*timing).then(std::time::Instant::now);
                    let result = apply_copy(
                        CopyInput {
                            ctx,
                            frame,
                            layers: layer_index,
                            textures,
                            gpu,
                            pipelines,
                            targets,
                            surfaces,
                            contents,
                            bases,
                            writes: &mut *writes,
                            backbuffer: *backbuffer,
                            backbuffer_gpu,
                            screen_surface: *screen_surface,
                            text,
                            acc,
                            reads,
                            dedup: snapshot_dedup,
                            tuning: *tuning,
                        },
                        pass_target,
                        copy,
                    );
                    if let Some(start) = copy_start {
                        **copy_time += start.elapsed();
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
