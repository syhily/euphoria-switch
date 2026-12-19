use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;

use yu_gfx::CompositorFrame;
use yu_gfx::CopySource;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::PassTarget;

use crate::wgpu::plan::text::base_token_of;
use crate::wgpu::surfaces::Contents;
use crate::wgpu::surfaces::LayerSurfaces;
use crate::wgpu::textures::TargetSet;
pub(crate) fn sync_layers_and_force_materialize(
    chain_index: &mut BTreeMap<LayerId, usize>,
    contents: &mut Contents,
    frame: &CompositorFrame,
    plan_layers: &[Arc<Layer>],
    surfaces: &mut LayerSurfaces,
    targets: &mut TargetSet,
) -> BTreeSet<LayerId> {
    for layer in plan_layers {
        let token = base_token_of(frame, targets, &layer.id, Some(layer), None);
        if surfaces.sync_base(&layer.id, token) {
            contents.remove(&layer.id);
            continue;
        }
        if let Some(raw) = surfaces.raw_content(&layer.id) {
            contents.insert(layer.id.clone(), raw);
            contents.set_base(&layer.id, layer.texture.clone());
        } else if let Some(content) = surfaces.content(&layer.id) {
            contents.insert(layer.id.clone(), content.clone());
            contents.set_base(&layer.id, layer.texture.clone());
        }
    }
    let mut first_read: BTreeMap<LayerId, u64> = BTreeMap::new();
    {
        let mut chain_seqs: BTreeMap<LayerId, Vec<u64>> = BTreeMap::new();
        for pass in &frame.passes {
            let PassTarget::Texture(_) = &pass.target else {
                continue;
            };
            for op in &pass.ops {
                if op.status() != OpStatus::Executable {
                    continue;
                }
                match op {
                    Op::Image(image) => {
                        let dest = image.target.as_ref().unwrap_or(&image.source);
                        chain_seqs.entry(dest.clone()).or_default().push(image.seq);
                        if surfaces.last_applied_seq(dest).is_some_and(|last| image.seq <= last) {
                            continue;
                        }
                        if &image.source != dest {
                            first_read.entry(image.source.clone()).or_insert(image.seq);
                        }
                        if let Some(source2) = &image.source2 {
                            if source2 != dest {
                                first_read.entry(source2.clone()).or_insert(image.seq);
                            }
                        }
                    }
                    Op::Copy(copy) => {
                        if let CopySource::Layer(id) = &copy.source {
                            if id != &copy.dest {
                                first_read.entry(id.clone()).or_insert(copy.seq);
                            }
                        }
                    }
                    _ => {}
                }
            }
        }
        for (layer, seqs) in chain_seqs {
            let applied = surfaces.applied_len(&layer);
            if applied == 0 {
                continue;
            }
            if let Some(&prefix) = frame.image_prefixes.get(&layer) {
                if seqs.first().is_some_and(|&seq| seq > prefix) {
                    if let Some((len, content)) = surfaces.prepare_image_suffix(&layer, prefix) {
                        contents.insert(layer.clone(), content);
                        chain_index.insert(layer, len);
                        continue;
                    }
                }
            }
            let mut common = 0usize;
            while common < applied
                && common < seqs.len()
                && surfaces.applied_at(&layer, common).map(|entry| entry.0) == Some(seqs[common])
            {
                common += 1;
            }
            if common < applied {
                surfaces.truncate_applied(&layer, 0);
                surfaces.clear_content(&layer);
                contents.remove(&layer);
            }
        }
    }
    let force_materialize: BTreeSet<LayerId> = first_read
        .into_iter()
        .filter(|(id, seq)| surfaces.last_applied_seq(id).is_some_and(|last| last >= *seq))
        .map(|(id, _)| id)
        .collect();
    force_materialize
}
