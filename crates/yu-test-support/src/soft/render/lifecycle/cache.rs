use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::sync::Arc;

use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::PassTarget;
use yu_gfx::Pixels;
use yu_gfx::TextureRef;
use yu_render::core::RenderReport;
use yu_render::core::Surface;

use crate::soft::render::Snapshots;
use crate::soft::render::lifecycle::frame_state::RenderState;
use crate::soft::render::share_pixels;

pub(super) struct PrefixCheckpoint {
    pub(super) prefix_len: usize,
    pub(super) ops_prefix: Vec<Op>,
    pub(super) snapshot_pins: Vec<(CopyId, Arc<Surface>)>,
    pub(super) surface: Surface,
    pub(super) texture_overrides: BTreeMap<LayerId, Pixels>,
    pub(super) override_bases: BTreeMap<LayerId, yu_gfx::TextureRef>,
    pub(super) text_override_ids: BTreeSet<LayerId>,
    pub(super) text_composed: BTreeSet<LayerId>,
    pub(super) skipped: BTreeMap<(&'static str, String, String, String), u32>,
    pub(super) report: RenderReport,
    pub(super) diffusion_seed: u32,
}

pub(super) struct ScreenCache {
    pub(super) viewport_width: u32,
    pub(super) viewport_height: u32,
    pub(super) clear: Clear,
    pub(super) filter: Option<yu_gfx::TextureFilter>,
    pub(super) color_space: yu_gfx::ColorSpace,
    pub(super) non_screen_passes: Vec<PassSnapshot>,
    pub(super) screen_ops: Vec<Op>,
    pub(super) frozen_pixels: std::collections::BTreeMap<yu_gfx::CopyId, yu_gfx::FrozenSurface>,
    pub(super) checkpoint: Option<PrefixCheckpoint>,
    pub(super) final_surface: Option<Arc<Surface>>,
    pub(super) final_report: Option<RenderReport>,
}

#[derive(Clone)]
pub(super) struct PassSnapshot {
    pub(super) is_offscreen: bool,
    pub(super) id: Option<LayerId>,
    pub(super) clear: Option<Clear>,
    pub(super) ops: Vec<Op>,
}

pub(super) fn snapshot_checkpoint(
    prefix_len: usize,
    ops_prefix: &[Op],
    surface: &Surface,
    snapshots: &Snapshots,
    st: &RenderState,
) -> PrefixCheckpoint {
    let mut snapshot_pins: Vec<(CopyId, Arc<Surface>)> = Vec::new();
    for op in ops_prefix {
        if let Op::Layer(l) = op
            && let TextureRef::Snapshot(id) = &l.texture
            && let Some(snap) = snapshots.get(id)
            && !snapshot_pins.iter().any(|(existing, _)| existing == id)
        {
            snapshot_pins.push((*id, Arc::clone(snap.resolve())));
        }
    }
    PrefixCheckpoint {
        prefix_len,
        ops_prefix: ops_prefix.to_vec(),
        snapshot_pins,
        surface: surface.clone(),
        texture_overrides: share_pixels(&st.texture_overrides),
        override_bases: st.override_bases.clone(),
        text_override_ids: st.text_override_ids.clone(),
        text_composed: st.text_composed.clone(),
        skipped: st.skipped.clone(),
        report: {
            let mut r = render_report_snapshot(st);
            r.frame = 0;
            r
        },
        diffusion_seed: *st.diffusion_seed,
    }
}

pub(super) fn render_report_snapshot(st: &RenderState) -> RenderReport {
    let mut report = st.report.clone();
    report.skipped = st
        .skipped
        .iter()
        .map(|((kind, reason, detail, target), count)| yu_render::core::SkippedOp {
            kind,
            reason: reason.clone(),
            detail: detail.clone(),
            target: target.clone(),
            count: *count,
        })
        .collect();
    report
}

pub(super) fn update_report_identity(report: &mut RenderReport, frame: &CompositorFrame) {
    report.frame = frame.frame;
    report.layers = frame.layers.len();
    report.active_layers = frame.layers.len();
    report.visible_layers = frame.layers.iter().filter(|l| l.visible).count();
}

pub(super) fn frame_cacheable(frame: &CompositorFrame) -> bool {
    if frame
        .passes
        .iter()
        .filter(|p| matches!(p.target, PassTarget::Screen))
        .count()
        != 1
    {
        return false;
    }
    let Some(last) = frame.passes.last() else {
        return false;
    };
    if !matches!(last.target, PassTarget::Screen) {
        return false;
    }
    last.ops.iter().all(op_cacheable)
}

fn op_cacheable(op: &Op) -> bool {
    match op {
        Op::Layer(l) => {
            op_status_cacheable(op)
                && !l.is_group()
                && matches!(
                    l.texture,
                    TextureRef::Asset(_) | TextureRef::SolidBlack1x1 | TextureRef::Snapshot(_) | TextureRef::None
                )
        }
        _ => false,
    }
}

fn op_status_cacheable(op: &Op) -> bool {
    matches!(op.status(), OpStatus::Executable | OpStatus::Unimplemented(_))
}

pub(super) fn snapshot_non_screen_passes(frame: &CompositorFrame) -> Vec<PassSnapshot> {
    frame.passes[..frame.passes.len().saturating_sub(1)]
        .iter()
        .map(|p| {
            let id = match &p.target {
                PassTarget::Offscreen(id) => Some(id.clone()),
                PassTarget::Screen => None,
            };
            PassSnapshot {
                is_offscreen: matches!(p.target, PassTarget::Offscreen(_)),
                id,
                clear: p.clear,
                ops: p.ops.clone(),
            }
        })
        .collect()
}

pub(super) fn non_screen_passes_match(cached: &[PassSnapshot], current: &[PassSnapshot]) -> bool {
    if cached.len() != current.len() {
        return false;
    }
    for (a, b) in cached.iter().zip(current.iter()) {
        if a.is_offscreen != b.is_offscreen || a.id != b.id || a.clear != b.clear || a.ops.len() != b.ops.len() {
            return false;
        }
        for (oa, ob) in a.ops.iter().zip(b.ops.iter()) {
            if oa != ob {
                return false;
            }
        }
    }
    true
}

pub(super) fn cache_env_matches(cache: &ScreenCache, frame: &CompositorFrame) -> bool {
    cache.viewport_width == frame.viewport.width
        && cache.viewport_height == frame.viewport.height
        && cache.clear == frame.clear
        && cache.filter == Some(frame.filter)
        && cache.color_space == frame.color_space
        && cache.frozen_pixels == frame.frozen_pixels
}

pub(super) fn common_prefix_len(a: &[Op], b: &[Op], frame: &CompositorFrame) -> usize {
    let limit = a.len().min(b.len());
    let mut i = 0;
    while i < limit {
        if !op_visual_eq(&a[i], &b[i], frame, frame) {
            break;
        }
        i += 1;
    }
    i
}

fn layer_visual_eq(a: &Layer, b: &Layer, _fa: &CompositorFrame, _fb: &CompositorFrame) -> bool {
    a.id == b.id
        && a.visible == b.visible
        && a.status == b.status
        && a.blend == b.blend
        && a.alpha == b.alpha
        && a.texture == b.texture
        && a.fill == b.fill
        && a.transform == b.transform
        && a.kind == b.kind
        && a.alpha_aware == b.alpha_aware
        && a.movie == b.movie
}

pub(super) fn op_visual_eq(a: &Op, b: &Op, fa: &CompositorFrame, fb: &CompositorFrame) -> bool {
    match (a, b) {
        (Op::Layer(la), Op::Layer(lb)) => {
            layer_visual_eq(la, lb, fa, fb) && !has_target_text(fa, &la.id) && !has_target_text(fb, &lb.id)
        }
        (Op::Group(ga), Op::Group(gb)) => ga.offscreen == gb.offscreen && layer_visual_eq(&ga.layer, &gb.layer, fa, fb),
        _ => false,
    }
}

fn has_target_text(frame: &CompositorFrame, id: &LayerId) -> bool {
    if frame.text_draws.iter().any(|d| &d.target == id) {
        return true;
    }
    if frame.text_layout.as_ref().and_then(|l| l.target.as_ref()) == Some(id) {
        return true;
    }
    frame.text.iter().any(|t| &t.id == id)
}
