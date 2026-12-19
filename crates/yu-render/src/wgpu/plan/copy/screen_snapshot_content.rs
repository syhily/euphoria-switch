use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::PassTarget;
use yu_gfx::ScreenSnapshot;

use crate::core::TextComposer;
use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::TextUploads;
use crate::wgpu::plan::copy::compose_copy_pass;
use crate::wgpu::plan::text::apply_text;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
#[allow(clippy::too_many_arguments)]
pub(crate) fn screen_snapshot_content(
    ctx: &GpuContext,
    frame: &CompositorFrame,
    layers: &HashMap<&LayerId, &Layer>,
    snapshot: &ScreenSnapshot,
    textures: &mut TextureStore,
    gpu: &mut TextureCache,
    pipelines: &mut PipelineCache,
    targets: &mut TargetSet,
    surfaces: &mut LayerSurfaces,
    contents: &mut Contents,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    writes: &mut SurfaceWrites<'_>,
    text: &mut TextComposer,
    copy_id: yu_gfx::CopyId,
    tuning: crate::core::RenderTuning,
) -> Result<Rc<TexRef>, String> {
    let mut snap_frame = CompositorFrame::new(frame.frame, frame.viewport);
    snap_frame.dx_mode = frame.dx_mode;
    snap_frame.clear = frame.clear;
    snap_frame.color_space = frame.color_space;
    snap_frame.filter = frame.filter;
    snap_frame.image_probe_order = frame.image_probe_order.clone();
    snap_frame.layers = snapshot.replay_layers();
    let snap_layers: HashMap<&LayerId, &Layer> = snap_frame.layers.iter().map(|l| (&l.id, l.as_ref())).collect();
    snap_frame.passes = snapshot.passes.clone();
    snap_frame.text_draws = snapshot.text_draws.clone();
    snap_frame.text_revisions = snapshot.text_revisions.clone();
    snap_frame.text_layout = snapshot.text_layout.clone();
    let screen_pass = snapshot
        .passes
        .iter()
        .find(|pass| matches!(pass.target, PassTarget::Screen))
        .ok_or_else(|| "gfx.copy.screen_snapshot.pass_missing".to_string())?;
    let target = surfaces.acquire(ctx, frame.viewport.width, frame.viewport.height, "frozen screen")?;

    let mut snap_contents = contents.clone();

    let mut snap_bases = bases.clone();
    for snap_layer in &snap_frame.layers {
        let id = &snap_layer.id;
        if layers.get(id).is_some_and(|live| live.texture != snap_layer.texture) {
            snap_contents.remove(id);
            continue;
        }
        if snap_contents.contains_key(id) {
            continue;
        }
        if let Some(raw) = surfaces.raw_content(id) {
            snap_contents.insert(id.clone(), raw);
        } else if let Some(content) = surfaces.content(id) {
            snap_contents.insert(id.clone(), content.clone());
        }
        snap_contents.set_base(id, snap_layer.texture.clone());
    }

    let mut snap_surfaces = targets.take_snapshot_surfaces(copy_id);
    {
        let mut local = Accum::new(&snap_frame);
        let mut uploads = TextUploads::default();
        let mut no_gpu: Option<crate::wgpu::text_gpu::TextGpuRenderer> = None;
        let mut jobs = Vec::new();

        apply_text(
            ctx,
            &snap_frame,
            &snap_layers,
            textures,
            gpu,
            pipelines,
            &mut snap_surfaces,
            &mut snap_contents,
            &mut snap_bases,
            &mut uploads,
            text,
            &mut local,
            targets,
            &mut no_gpu,
            &mut jobs,
            tuning,
        );

        for id in uploads.clear() {
            gpu.remove(id, pipelines);
        }
    }
    targets.put_snapshot_surfaces(copy_id, snap_surfaces);
    compose_copy_pass(
        ctx,
        &snap_frame,
        textures,
        gpu,
        pipelines,
        targets,
        &snap_layers,
        &mut snap_contents,
        &mut snap_bases,
        writes,
        &target,
        &screen_pass.ops,
        frame.clear,
    )?;
    Ok(target)
}
