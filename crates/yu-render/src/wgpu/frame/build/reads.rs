use std::collections::BTreeSet;

use yu_gfx::CompositorFrame;
use yu_gfx::CopySource;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::TextureRef;

use crate::wgpu::frame::PlanReads;
use crate::wgpu::textures::TargetSet;

pub(crate) fn plan_reads(frame: &CompositorFrame, targets: &TargetSet) -> PlanReads {
    if !targets.defer_enabled() {
        return PlanReads::default();
    }
    let mut reads = PlanReads {
        snapshots: BTreeSet::new(),
        layers: BTreeSet::new(),
    };
    for pass in &frame.passes {
        for op in &pass.ops {
            if op.status() != OpStatus::Executable {
                continue;
            }
            match op {
                Op::Layer(layer) => {
                    reads.layers.insert(layer.id.clone());
                    if let Some(mask) = &layer.mask {
                        reads.layers.insert(mask.clone());
                    }
                }
                Op::Group(group) => {
                    reads.layers.insert(group.layer.id.clone());
                    if let Some(mask) = &group.layer.mask {
                        reads.layers.insert(mask.clone());
                    }
                }
                Op::Transition(transition) => {
                    reads.layers.insert(transition.layer.id.clone());
                    if let Some(mask) = &transition.layer.mask {
                        reads.layers.insert(mask.clone());
                    }
                    for texture in std::iter::once(&transition.from)
                        .chain(transition.to.iter())
                        .chain(transition.to_base.iter())
                    {
                        if let TextureRef::Snapshot(id) = texture {
                            reads.snapshots.insert(*id);
                        }
                    }
                }
                Op::Mask(mask) => {
                    reads.layers.insert(mask.layer.id.clone());
                    reads.layers.insert(mask.mask.clone());
                }
                Op::Copy(copy) => {
                    if let CopySource::Layer(id) = &copy.source {
                        reads.layers.insert(id.clone());
                    }
                    if let Some(TextureRef::Snapshot(id)) = &copy.source_texture {
                        reads.snapshots.insert(*id);
                    }
                }
                Op::Image(image) => {
                    reads.layers.insert(image.source.clone());
                    if let Some(source2) = &image.source2 {
                        reads.layers.insert(source2.clone());
                    }
                    if let Some(source3) = &image.source3 {
                        reads.layers.insert(source3.clone());
                    }
                    if let Some(target) = &image.target {
                        reads.layers.insert(target.clone());
                    }
                    for texture in image
                        .source_texture
                        .iter()
                        .chain(image.target_base.iter().map(|base| &base.texture))
                    {
                        if let TextureRef::Snapshot(id) = texture {
                            reads.snapshots.insert(*id);
                        }
                    }
                }
            }
        }
    }
    for id in frame.text_revisions.keys() {
        reads.layers.insert(id.clone());
    }
    for (id, snapshot) in &frame.screen_snapshots {
        if !targets.has_snapshot(*id) {
            reads.snapshots.extend(snapshot.snapshot_textures.iter().copied());
        }
    }
    for layer in &frame.layers {
        if reads.layers.contains(&layer.id)
            && let TextureRef::Snapshot(snapshot) = &layer.texture
        {
            reads.snapshots.insert(*snapshot);
        }
    }
    reads
}
