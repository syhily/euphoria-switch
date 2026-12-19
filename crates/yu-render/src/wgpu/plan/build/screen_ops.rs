use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

use wgpu::BindGroup;
use wgpu::Buffer;
use wgpu::TextureView;
use yu_diag::Diag;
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
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::TextureCache;
use crate::wgpu::textures::Vertex;
#[allow(clippy::too_many_arguments)]
pub(crate) fn plan_screen_pass_ops(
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
    views: &mut BTreeMap<u64, TextureView>,
) -> Result<(), Diag> {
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
