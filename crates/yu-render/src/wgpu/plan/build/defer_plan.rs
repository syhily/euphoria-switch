use std::collections::BTreeMap;
use std::collections::HashMap;
use std::rc::Rc;

use wgpu::BindGroup;
use wgpu::Buffer;
use wgpu::Texture;
use wgpu::TextureView;
use yu_diag::Diag;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::wgpu::device::GpuContext;
use crate::wgpu::device::code;
use crate::wgpu::passes::PlannedPass;
use crate::wgpu::passes::SurfaceWrites;
use crate::wgpu::pipelines::PipelineCache;
use crate::wgpu::plan::PlanReads;
use crate::wgpu::plan::copy::materialize_snapshot_copy;
use crate::wgpu::plan::snapshot_content;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::surfaces::TexRef;
use crate::wgpu::textures::TargetSet;
use crate::wgpu::textures::Vertex;
pub(crate) fn prepare_deferred_targets(
    aux: &mut Vec<BindGroup>,
    contents: &mut Contents,
    ctx: &GpuContext,
    keepalive: &mut BTreeMap<u64, Rc<TexRef>>,
    layer_index: &HashMap<&LayerId, &Layer>,
    passes: &mut Vec<PlannedPass>,
    pipelines: &mut PipelineCache,
    reads: &PlanReads,
    surfaces: &mut LayerSurfaces,
    targets: &mut TargetSet,
    textures_map: &mut BTreeMap<u64, Texture>,
    transition_bind_groups: &mut Vec<BindGroup>,
    transition_buffers: &mut Vec<Buffer>,
    vertices: &mut Vec<Vertex>,
    views: &mut BTreeMap<u64, TextureView>,
) -> Result<(), Diag> {
    if targets.defer_enabled() {
        let pending = targets.deferred_ids();
        let mut crops = BTreeMap::new();
        for id in pending {
            let needed = reads.snapshots.contains(&id)
                || targets
                    .deferred_snapshot(id)
                    .is_some_and(|snap| reads.layers.contains(&snap.dest));
            if !needed {
                continue;
            }
            let Some(snapshot) = targets.take_deferred(id) else {
                continue;
            };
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
            let key = snapshot.source.is_identity().then_some((
                snapshot.source.tex.id,
                snapshot.clip_x0,
                snapshot.clip_y0,
                snapshot.clip_w,
                snapshot.clip_h,
                snapshot.out_w,
                snapshot.out_h,
            ));
            let tex = if let Some(hit) = key.and_then(|key| crops.get(&key)) {
                surfaces.note_alias_hit();
                surfaces.stats_mut().snapshot_deduped += 1;
                Rc::clone(hit)
            } else {
                let tex =
                    materialize_snapshot_copy(ctx, pipelines, surfaces, &mut writes, &snapshot).map_err(|detail| {
                        Diag::fatal(code::TARGET, yu_diag::Boundary::Platform)
                            .with_detail(format!("deferred snapshot {} failed to materialize: {detail}", id.0))
                    })?;
                if let Some(key) = key {
                    crops.insert(key, Rc::clone(&tex));
                }
                tex
            };
            let content = snapshot_content(id, tex.clone());
            let dest_uses_snapshot = layer_index
                .get(&snapshot.dest)
                .is_some_and(|layer| matches!(& layer.texture, TextureRef::Snapshot(sid) if * sid == id));
            targets.set_snapshot(id, tex);
            if dest_uses_snapshot {
                surfaces.set_content(&snapshot.dest, content.clone());
                contents.insert(snapshot.dest.clone(), content);
            }
        }
    }
    Ok(())
}
