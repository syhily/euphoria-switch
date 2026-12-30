use std::collections::HashMap;
use std::rc::Rc;

use yu_diag::Diag;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::PassTarget;
use yu_gfx::ScreenSnapshot;

use crate::core::report::code_diag;
use crate::wgpu::frame::TextUploads;
use crate::wgpu::frame::copy::compose_copy_pass;
use crate::wgpu::frame::passes::Accum;
use crate::wgpu::frame::text::TextPassInput;
use crate::wgpu::frame::text::apply_text;
use crate::wgpu::surfaces::TexRef;

pub(crate) fn screen_snapshot_content(
    input: &mut crate::wgpu::frame::copy::CopyInput<'_, '_>,
    snapshot: &ScreenSnapshot,
    copy_id: yu_gfx::CopyId,
) -> Result<Rc<TexRef>, Diag> {
    let crate::wgpu::frame::copy::CopyInput {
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
        text,
        ..
    } = input;
    let mut snap_frame = CompositorFrame::new(frame.frame, frame.viewport);
    snap_frame.clear = frame.clear;
    snap_frame.color_space = frame.color_space;
    snap_frame.filter = frame.filter;
    snap_frame.image_probe_order.clone_from(&frame.image_probe_order);
    snap_frame.layers = snapshot.replay_layers();
    let snap_layers: HashMap<&LayerId, &Layer> = snap_frame.layers.iter().map(|l| (&l.id, l.as_ref())).collect();
    snap_frame.passes.clone_from(&snapshot.passes);
    snap_frame.text_draws = snapshot.text_draws.clone();
    snap_frame.text_revisions = snapshot.text_revisions.clone();
    snap_frame.text_layout.clone_from(&snapshot.text_layout);
    let screen_pass = snapshot
        .passes
        .iter()
        .find(|pass| matches!(pass.target, PassTarget::Screen))
        .ok_or_else(|| code_diag("gfx.copy.screen_snapshot.pass_missing"))?;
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
        let mut local_passes = Vec::new();
        let mut local_vertices = Vec::new();

        apply_text(TextPassInput {
            ctx,
            frame: &snap_frame,
            layers: &snap_layers,
            textures,
            gpu,
            pipelines,
            surfaces: &mut snap_surfaces,
            contents: &mut snap_contents,
            bases: &mut snap_bases,
            text_uploads: &mut uploads,
            text,
            acc: &mut local,
            targets,
            text_gpu: &mut no_gpu,
            passes: &mut local_passes,
            vertices: &mut local_vertices,
            views: writes.views,
            textures_map: writes.textures,
        });

        for id in uploads.clear() {
            gpu.remove(id, pipelines);
        }
    }
    targets.put_snapshot_surfaces(copy_id, snap_surfaces);
    compose_copy_pass(
        crate::wgpu::frame::copy::CopyPassInput {
            ctx,
            frame: &snap_frame,
            textures,
            gpu,
            pipelines,
            targets,
            layers: &snap_layers,
            contents: &snap_contents,
            bases: &mut snap_bases,
            writes,
        },
        &target,
        &screen_pass.ops,
        frame.clear,
        input.tuning.exact_compute,
    )?;
    Ok(target)
}
