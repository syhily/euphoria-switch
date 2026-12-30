use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::CopySource;
use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::PassTarget;

use crate::wgpu::frame::image_target;
use crate::wgpu::surfaces::TexRef;

#[derive(Default)]
pub(super) struct MergePatches {
    pub(super) eligible: BTreeSet<LayerId>,
    pub(super) private: BTreeMap<LayerId, u64>,
    pub(super) patches: BTreeMap<(u32, u32), Rc<TexRef>>,
}

impl MergePatches {
    pub(super) fn clear(&mut self) {
        self.eligible.clear();
        self.private.clear();
        self.patches.clear();
    }

    pub(super) fn populate(&mut self, frame: &CompositorFrame) {
        self.clear();
        let mut counts = BTreeMap::<LayerId, usize>::new();
        let mut blocked = BTreeSet::new();
        for pass in &frame.passes {
            if !matches!(pass.target, PassTarget::Texture(_)) {
                continue;
            }
            for op in &pass.ops {
                if op.status() != OpStatus::Executable {
                    continue;
                }
                match op {
                    Op::Copy(copy) => {
                        let CopySource::Layer(source) = &copy.source else {
                            return;
                        };
                        blocked.insert(source.clone());
                        blocked.insert(copy.dest.clone());
                    }
                    Op::Image(image) => {
                        let target = image.target.as_ref().unwrap_or(&image.source);
                        if image.action == ImageAction::Merge && target != &image.source {
                            *counts.entry(target.clone()).or_default() += 1;
                        }

                        if &image.source != target {
                            blocked.insert(image.source.clone());
                        } else if !matches!(image.action, ImageAction::RectPaint3) {
                            blocked.insert(target.clone());
                        }
                        blocked.extend(image.source2.iter().chain(&image.source3).cloned());
                    }
                    _ => {}
                }
            }
        }
        self.eligible = counts
            .into_iter()
            .filter_map(|(id, count)| (count >= 2 && !blocked.contains(&id)).then_some(id))
            .collect();
    }
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub(super) struct SnapshotDedupKey {
    pub(super) source_tex: u64,
    pub(super) source_hash: u64,
    pub(super) x0: i64,
    pub(super) y0: i64,
    pub(super) x1: i64,
    pub(super) y1: i64,
    pub(super) out_w: u32,
    pub(super) out_h: u32,
    pub(super) full: bool,
}

pub(super) fn image_full_overwrite(image: &ImageOp) -> bool {
    if matches!(&image.action, ImageAction::Other("transition")) {
        return image.source2.is_some() && image.x.is_none() && image.y.is_none();
    }

    if matches!(&image.action, ImageAction::Other("transition2")) {
        return false;
    }
    if image.region_from_fixed || image.x.is_some() || image.y.is_some() || image.x2.is_some() || image.y2.is_some() {
        return false;
    }
    matches!(image.action, ImageAction::RectPaint | ImageAction::RectPaint3)
}

pub(super) fn dead_full_writes(frame: &CompositorFrame) -> BTreeSet<(LayerId, u64)> {
    let mut flat: Vec<Option<&ImageOp>> = Vec::new();
    for pass in &frame.passes {
        let PassTarget::Texture(_) = &pass.target else {
            continue;
        };
        for op in &pass.ops {
            if op.status() != OpStatus::Executable {
                continue;
            }
            match op {
                Op::Image(image) => flat.push(Some(image)),

                _ => flat.push(None),
            }
        }
    }
    let mut dead = BTreeSet::new();
    for pair in flat.windows(2) {
        let (Some(current), Some(next)) = (pair[0], pair[1]) else {
            continue;
        };
        if !image_full_overwrite(current) || !image_full_overwrite(next) {
            continue;
        }
        let target = image_target(current);
        if target != image_target(next) {
            continue;
        }

        if matches!(&next.action, ImageAction::Other("transition"))
            && (next.source == *target || next.source2.as_ref() == Some(target))
        {
            continue;
        }
        dead.insert((target.clone(), current.seq));
    }
    dead
}
