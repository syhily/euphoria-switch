use yu_diag::Diag;
use yu_gfx::PassTarget;

use super::PassOpsInput;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::PlannedTarget;
use crate::wgpu::passes::Planner;
use crate::wgpu::passes::clear_color;

pub(crate) fn plan_screen_pass_ops(input: PassOpsInput<'_>) -> Result<(), Diag> {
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
        trace_geometry,
        transition_bind_groups,
        transition_buffers,
        vertices,
        views,
    } = input;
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
                transition_bind_groups: &mut *transition_bind_groups,
                transition_buffers: &mut *transition_buffers,
                dst_width: width,
                dst_height: height,
                counted: true,
                trace_geometry: *trace_geometry,
            };
            for op in &pass.ops {
                planner.plan_op(op, &mut planned)?;
            }
        }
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
