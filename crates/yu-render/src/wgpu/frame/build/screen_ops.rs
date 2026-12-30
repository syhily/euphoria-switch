use yu_diag::Diag;
use yu_gfx::PassTarget;

use crate::wgpu::frame::build::PassOpsInput;
use crate::wgpu::frame::passes::PlannedPass;
use crate::wgpu::frame::passes::PlannedTarget;
use crate::wgpu::frame::passes::Planner;
use crate::wgpu::frame::passes::clear_color;

pub(crate) fn plan_screen_pass_ops(
    input: PassOpsInput<'_>,
    screen_content: crate::wgpu::frame::passes::ScreenContentInput<'_>,
) -> Result<(), Diag> {
    let PassOpsInput {
        acc,
        bases,
        contents,
        ctx,
        frame,
        gpu,
        layer_index,
        passes,
        pipelines,
        targets,
        textures,
        vertices,
        views,
        exact_compute,
        raster_simple,
    } = input;
    let crate::wgpu::frame::passes::ScreenContentInput {
        previous,
        pending,
        reuse,
    } = screen_content;
    let mut screen_planned = false;
    for pass in &frame.passes {
        if !matches!(pass.target, PassTarget::Screen) {
            continue;
        }
        acc.passes += 1;
        let (width, height) = (frame.viewport.width, frame.viewport.height);
        targets.ensure_screen(ctx, width, height, pipelines)?;
        if let Some(screen) = targets.screen() {
            views.insert(screen.id, screen.view.clone());
        }
        let mut planned = PlannedPass {
            target: Some(PlannedTarget::Screen),
            clear: clear_color(frame.clear),
            first_vertex: vertices.len() as u32,
            ..PlannedPass::default()
        };
        {
            let mut planner = Planner {
                ctx,
                frame,
                layers: layer_index,
                textures,
                gpu,
                pipelines,
                targets,
                vertices: &mut *vertices,
                acc: &mut *acc,
                contents,
                bases: &mut *bases,
                views: &*views,
                dst_width: width,
                dst_height: height,
                counted: true,
                exact_compute,
                raster_layers: raster_simple && !crate::wgpu::frame::passes::frame_reads_screen(frame),
            };
            for op in &pass.ops {
                planner.plan_op(op, &mut planned)?;
            }
        }
        let target = targets.screen().map_or(0, |screen| screen.id);
        let mut content = crate::wgpu::frame::passes::ScreenContent {
            target,
            clear: frame.clear,
            sigs: planned.draws.iter().map(|draw| draw.sig).collect(),
        };
        if reuse
            && !screen_planned
            && planned.batch_exact.is_empty()
            && let Some(previous) =
                previous.filter(|previous| previous.target == target && previous.clear == frame.clear)
        {
            let matched = content
                .sigs
                .iter()
                .zip(&previous.sigs)
                .take_while(|(a, b)| a.is_some() && a == b)
                .count();
            let prefix = if matched == previous.sigs.len() { matched } else { 0 };
            planned.prefix = prefix;
            planned.load = prefix > 0;
            content.sigs[..prefix].copy_from_slice(&previous.sigs[..prefix]);
        }
        *pending = Some(content);
        passes.push(planned);
        screen_planned = true;
    }
    if !screen_planned {
        let (width, height) = (frame.viewport.width, frame.viewport.height);
        targets.ensure_screen(ctx, width, height, pipelines)?;
        passes.push(PlannedPass {
            target: Some(PlannedTarget::Screen),
            clear: clear_color(frame.clear),
            first_vertex: vertices.len() as u32,
            ..PlannedPass::default()
        });
    }
    Ok(())
}
