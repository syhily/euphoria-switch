use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

use wgpu::BindGroup;
use wgpu::Buffer;
use wgpu::TextureView;
use yu_diag::Diag;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::PassTarget;

use crate::core::TextureStore;
use crate::wgpu::device::GpuContext;
use crate::wgpu::passes::Accum;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::PlannedTarget;
use crate::wgpu::passes::Planner;
use crate::wgpu::passes::clear_color;
use crate::wgpu::passes::group_surface_size;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
use crate::wgpu::textures::Vertex;
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_offscreen_pass_ops(
    acc: &mut Accum,
    bases: &mut BTreeMap<(LayerId, u64), Rc<TexRef>>,
    contents: &Contents,
    ctx: &GpuContext,
    frame: &CompositorFrame,
    gpu: &mut TextureCache,
    layer_index: &HashMap<&LayerId, &Layer>,
    passes: &mut Vec<PlannedPass>,
    pipelines: &mut PipelineCache,
    targets: &mut TargetSet,
    textures: &mut TextureStore,
    trace_geometry: &bool,
    transition_bind_groups: &mut Vec<BindGroup>,
    transition_buffers: &mut Vec<Buffer>,
    vertices: &mut Vec<Vertex>,
    views: &BTreeMap<u64, TextureView>,
) -> Result<(), Diag> {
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
                layers: &layer_index,
                textures,
                gpu,
                pipelines,
                targets,
                vertices: &mut *vertices,
                acc: &mut *acc,
                contents: &contents,
                bases: &mut *bases,
                views: &views,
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
