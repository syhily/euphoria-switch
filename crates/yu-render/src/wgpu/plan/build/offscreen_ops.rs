use yu_diag::Diag;
use yu_gfx::Clear;
use yu_gfx::PassTarget;

use super::PassOpsInput;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::PlannedTarget;
use crate::wgpu::passes::Planner;
use crate::wgpu::passes::clear_color;
use crate::wgpu::passes::group_surface_size;

pub(crate) fn plan_offscreen_pass_ops(input: PassOpsInput<'_>) -> Result<(), Diag> {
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
    for pass in &frame.passes {
        let PassTarget::Offscreen(id) = &pass.target else {
            continue;
        };
        acc.passes += 1;
        let (width, height) = group_surface_size(frame, id);
        if width == 0 || height == 0 {
            for op in &pass.ops {
                acc.ops_total += 1;
                acc.skip(op, "group.size.zero");
            }
            continue;
        }
        targets.ensure_offscreen(ctx, id, width, height, pipelines)?;
        let mut planned = PlannedPass {
            target: Some(PlannedTarget::Offscreen(id.clone())),
            clear: clear_color(pass.clear.unwrap_or(Clear::explicit([0, 0, 0, 0]))),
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
                views,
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
        acc.offscreen_passes += 1;
    }
    Ok(())
}
