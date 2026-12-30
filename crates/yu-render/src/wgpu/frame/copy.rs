mod apply;
mod screen_snapshot_content;

use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

pub(super) use apply::CopyInput;
pub(super) use apply::apply_copy;
use yu_diag::Diag;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;

use crate::core::Surface;
use crate::core::TextureStore;
use crate::core::report::code_diag;
use crate::wgpu::device::GpuContext;
use crate::wgpu::frame::image::BlitCopyRegion;
use crate::wgpu::frame::image::materialize;
use crate::wgpu::frame::image::push_blit;
use crate::wgpu::frame::passes::Accum;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::frame::passes::Planner;
use crate::wgpu::frame::passes::SurfaceWrites;
use crate::wgpu::frame::passes::clear_color;
use crate::wgpu::frame::passes::hash_rgba;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::DeferredSnapshot;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;

pub(super) fn materialize_snapshot_copy(
    ctx: &GpuContext,
    pipelines: &mut PipelineCache,
    surfaces: &mut LayerSurfaces,
    writes: &mut SurfaceWrites<'_>,
    snapshot: &DeferredSnapshot,
) -> Result<Rc<TexRef>, Diag> {
    let materialized = materialize(ctx, pipelines, surfaces, writes, &snapshot.source, "copy source")?;
    crop_texture(
        ctx,
        surfaces,
        writes,
        &materialized.tex,
        (snapshot.out_w, snapshot.out_h),
        (snapshot.clip_x0 as u32, snapshot.clip_y0 as u32),
        (snapshot.clip_w, snapshot.clip_h),
    )
}

pub(super) fn crop_texture(
    ctx: &GpuContext,
    surfaces: &mut LayerSurfaces,
    writes: &mut SurfaceWrites<'_>,
    source: &Rc<TexRef>,
    (out_w, out_h): (u32, u32),
    origin: (u32, u32),
    (width, height): (u32, u32),
) -> Result<Rc<TexRef>, Diag> {
    let out = surfaces.acquire(ctx, out_w, out_h, "copy snapshot")?;
    writes.remember(&out);

    if width < out_w || height < out_h {
        let mut pass = PlannedPass {
            target: Some(PlannedTarget::Commands),
            ..PlannedPass::default()
        };
        pass.clear_targets.push(out.id);
        writes.passes.push(pass);
    }
    if width == 0 || height == 0 {
        return Ok(out);
    }
    push_blit(
        writes,
        "copy",
        source,
        &out,
        BlitCopyRegion {
            src_origin: origin,
            dst_origin: (0, 0),
            width,
            height,
        },
    )?;
    surfaces.stats_mut().blits += 1;
    Ok(out)
}

pub(super) fn backbuffer_content(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    backbuffer: Option<&Surface>,
    backbuffer_gpu: &mut Option<(u64, u64)>,
    writes: &mut SurfaceWrites<'_>,
) -> Result<Content, Diag> {
    let Some(buffer) = backbuffer else {
        let (width, height) = (frame.viewport.width, frame.viewport.height);
        let rgba = frame
            .clear
            .rgba
            .iter()
            .copied()
            .cycle()
            .take(width as usize * height as usize * 4)
            .collect::<Vec<u8>>();
        let id = gpu.upload(ctx, width, height, &rgba, "backbuffer initial clear")?;
        let uploaded = gpu.get(id).ok_or_else(|| code_diag("gpu.upload_missing"))?;
        let tex = Rc::new(TexRef {
            id,
            width: uploaded.width,
            height: uploaded.height,
            texture: uploaded.texture.clone(),
            view: uploaded.view.clone(),
        });

        gpu.remove(id, pipelines);
        writes.remember(&tex);
        return Ok(Content::identity(tex, 0));
    };
    let hash = hash_rgba(buffer.width, buffer.height, &buffer.rgba);
    if let Some((cached, id)) = *backbuffer_gpu
        && cached == hash
        && let Some(uploaded) = gpu.get(id)
    {
        let tex = Rc::new(TexRef {
            id,
            width: uploaded.width,
            height: uploaded.height,
            texture: uploaded.texture.clone(),
            view: uploaded.view.clone(),
        });
        writes.remember(&tex);
        return Ok(Content::identity(tex, hash));
    }
    let id = gpu.upload(ctx, buffer.width, buffer.height, &buffer.rgba, "backbuffer")?;

    if let Some((_, old_id)) = *backbuffer_gpu {
        gpu.remove(old_id, pipelines);
    }
    *backbuffer_gpu = Some((hash, id));
    let uploaded = gpu.get(id).ok_or_else(|| code_diag("gpu.upload_missing"))?;
    let tex = Rc::new(TexRef {
        id,
        width: uploaded.width,
        height: uploaded.height,
        texture: uploaded.texture.clone(),
        view: uploaded.view.clone(),
    });
    writes.remember(&tex);
    Ok(Content::identity(tex, hash))
}

pub(super) struct CopyPassInput<'a, 'w> {
    pub(super) ctx: &'a GpuContext,
    pub(super) frame: &'a CompositorFrame,
    pub(super) textures: &'a mut TextureStore,
    pub(super) gpu: &'a mut TextureCache,
    pub(super) pipelines: &'a mut PipelineCache,
    pub(super) targets: &'a mut TargetSet,
    pub(super) layers: &'a HashMap<&'a LayerId, &'a Layer>,
    pub(super) contents: &'a Contents,
    pub(super) bases: &'a mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    pub(super) writes: &'a mut SurfaceWrites<'w>,
}

pub(super) fn compose_copy_pass(
    input: CopyPassInput<'_, '_>,
    target: &Rc<TexRef>,
    ops: &[Op],
    clear: Clear,
    exact_compute: bool,
) -> Result<(), Diag> {
    let CopyPassInput {
        ctx,
        frame,
        textures,
        gpu,
        pipelines,
        targets,
        layers,
        contents,
        bases,
        writes,
    } = input;
    let (width, height) = (target.width, target.height);
    writes.remember(target);
    let mut planned = PlannedPass {
        target: Some(PlannedTarget::Surface(target.id)),
        clear: clear_color(clear),
        first_vertex: writes.vertices.len() as u32,
        ..PlannedPass::default()
    };
    {
        let mut local = Accum::new(frame);
        let mut planner = Planner {
            ctx,
            frame,
            layers,
            textures,
            gpu,
            pipelines,
            targets,
            vertices: writes.vertices,
            acc: &mut local,
            contents,
            bases,
            views: writes.views,
            dst_width: width,
            dst_height: height,
            counted: false,
            exact_compute,
            raster_layers: false,
        };
        for op in ops {
            planner.plan_op(op, &mut planned)?;
        }
    }
    writes.passes.push(planned);
    Ok(())
}
