use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::PassTarget;
use yu_gfx::TextureRef;

use crate::core::ImageCacheKey;
use crate::core::RenderReport;
use crate::core::Surface;
use crate::soft::render::RenderOutput;
use crate::soft::render::Snapshot;
use crate::soft::render::Snapshots;
use crate::soft::render::copy::apply_copy_op;
use crate::soft::render::draw::draw_op;
use crate::soft::render::group_surface_size;
use crate::soft::render::image_op::apply_image_op;
use crate::soft::render::lifecycle::frame_state::RenderState;
use crate::soft::render::lifecycle::prune_snapshots;
use crate::soft::text::TextComposer;
use crate::soft::texture::Texture;
use crate::soft::texture::TextureStore;

struct PrefixCheckpoint {
    prefix_len: usize,
    ops_prefix: Vec<Op>,
    snapshot_pins: Vec<(CopyId, Arc<Surface>)>,
    surface: Surface,
    texture_overrides: BTreeMap<LayerId, Rc<Texture>>,
    override_bases: BTreeMap<LayerId, yu_gfx::TextureRef>,
    text_override_ids: BTreeSet<LayerId>,
    text_composed: BTreeSet<LayerId>,
    skipped: BTreeMap<(&'static str, String, String, String), u32>,
    failed_targets: BTreeSet<Vec<u8>>,
    report: RenderReport,
    diffusion_seed: u32,
}

struct ScreenCache {
    viewport_width: u32,
    viewport_height: u32,
    clear: Clear,
    filter: Option<yu_gfx::TextureFilter>,
    color_space: yu_gfx::ColorSpace,
    non_screen_passes: Vec<PassSnapshot>,
    screen_ops: Vec<Op>,
    checkpoint: Option<PrefixCheckpoint>,
    final_surface: Option<Arc<Surface>>,
    final_report: Option<RenderReport>,
}

#[derive(Clone)]
struct PassSnapshot {
    is_offscreen: bool,
    id: Option<LayerId>,
    clear: Option<Clear>,
    ops: Vec<Op>,
}

pub struct SoftRenderer {
    pub(crate) textures: TextureStore,
    pub(crate) snapshots: Snapshots,
    pub(crate) last_screen: Option<Arc<Surface>>,
    pub(crate) image_cache: BTreeMap<ImageCacheKey, Rc<Texture>>,
    pub(crate) text: TextComposer,
    pub(crate) diffusion_seed: u32,
    pub(crate) override_hash_memo: std::collections::HashMap<usize, (std::rc::Weak<Texture>, u64)>,
    screen_cache: Option<ScreenCache>,
    prefix_cache_enabled: bool,
}

impl SoftRenderer {
    pub fn new(textures: TextureStore) -> Self {
        Self::new_with_tuning(textures, crate::core::RenderTuning::default())
    }

    pub fn new_with_tuning(textures: TextureStore, tuning: crate::core::RenderTuning) -> Self {
        Self {
            textures,
            snapshots: BTreeMap::new(),
            last_screen: None,
            image_cache: BTreeMap::new(),
            text: TextComposer::with_tuning(tuning),
            diffusion_seed: 1,
            override_hash_memo: std::collections::HashMap::new(),
            screen_cache: None,
            prefix_cache_enabled: true,
        }
    }

    pub fn preload_assets(&mut self, keys: &[Vec<u8>]) -> (u64, u64) {
        self.textures.preload_parallel(keys);
        let mut errors = 0u64;
        for key in keys {
            if let Err(diag) = self.textures.resolve(key) {
                errors += 1;

                log::debug!(
                    target: "yu-render",
                    "[asset] preload miss key={}: {} {}",
                    String::from_utf8_lossy(key),
                    diag.code,
                    diag.detail
                );
            }
        }
        (keys.len() as u64, errors)
    }

    pub fn prefetch_assets(&mut self, keys: &[Vec<u8>]) -> u64 {
        self.textures.prefetch_request(keys)
    }

    pub fn prefetch_enabled(&self) -> bool {
        self.textures.prefetch_enabled()
    }

    pub fn set_prefix_cache_enabled(&mut self, enabled: bool) {
        self.prefix_cache_enabled = enabled;
        if !enabled {
            self.screen_cache = None;
        }
    }

    pub fn text_composer(&mut self) -> &mut TextComposer {
        &mut self.text
    }

    pub fn warm_text(&mut self) {
        let _ = self.text.warm();
    }

    pub fn reset(&mut self) {
        self.snapshots.clear();
        self.last_screen = None;
        self.image_cache.clear();
        self.screen_cache = None;

        self.text.clear_text_caches();
    }

    pub fn textures(&self) -> &TextureStore {
        &self.textures
    }

    pub fn textures_mut(&mut self) -> &mut TextureStore {
        &mut self.textures
    }

    pub fn asset_cached(&self, key: &[u8]) -> bool {
        self.textures.cached(key)
    }

    pub fn set_last_screen(&mut self, screen: Option<std::sync::Arc<Surface>>) {
        if screen.is_none() {
            self.screen_cache = None;
        }
        self.last_screen = screen;
    }

    pub fn snapshot_surface(&self, id: CopyId) -> Option<&Surface> {
        self.snapshots.get(&id).map(|entry| entry.resolve().as_ref())
    }

    pub fn snapshot_surface_arc(&self, id: CopyId) -> Option<Arc<Surface>> {
        self.snapshots.get(&id).map(|entry| entry.resolve().clone())
    }

    pub fn render_frame(&mut self, frame: &CompositorFrame) -> RenderOutput {
        self.textures.begin_frame_for(frame);
        prune_snapshots(&mut self.snapshots, frame);
        for (&id, pixels) in &frame.frozen_pixels {
            self.snapshots.entry(id).or_insert_with(|| Snapshot::frozen(pixels));
        }

        let screen_cacheable = self.prefix_cache_enabled && frame_cacheable(frame);
        let non_screen_passes = if screen_cacheable {
            snapshot_non_screen_passes(frame)
        } else {
            Vec::new()
        };
        let screen_ops: Vec<Op> = if screen_cacheable {
            frame.passes.last().map_or_else(Vec::new, |p| p.ops.clone())
        } else {
            Vec::new()
        };

        let mut matched_prefix = 0usize;
        let mut non_screen_unchanged = false;
        if screen_cacheable
            && let Some(cache) = &self.screen_cache
            && cache_env_matches(cache, frame)
        {
            non_screen_unchanged = non_screen_passes_match(&cache.non_screen_passes, &non_screen_passes);
            if non_screen_unchanged {
                matched_prefix = common_prefix_len(&cache.screen_ops, &screen_ops, frame);
            }
        }

        if screen_cacheable
            && non_screen_unchanged
            && matched_prefix == screen_ops.len()
            && let Some(cache) = &self.screen_cache
            && cache.screen_ops.len() == screen_ops.len()
            && let (Some(final_surface), Some(final_report)) = (&cache.final_surface, &cache.final_report)
        {
            let mut surface = (**final_surface).clone();
            for px in surface.rgba.chunks_exact_mut(4) {
                px[3] = 255;
            }
            let mut report = final_report.clone();
            update_report_identity(&mut report, frame);
            let surface = Arc::new(surface);
            self.last_screen = Some(Arc::clone(&surface));
            return RenderOutput { surface, report };
        }

        let old_checkpoint: Option<PrefixCheckpoint> = self.screen_cache.as_mut().and_then(|c| c.checkpoint.take());
        let restore_cp = old_checkpoint.as_ref().filter(|cp| {
            screen_cacheable
                && non_screen_unchanged
                && cp.snapshot_pins.iter().all(|(id, arc)| {
                    self.snapshots
                        .get(id)
                        .is_some_and(|snap| Arc::ptr_eq(snap.resolve(), arc))
                })
                && cp.prefix_len > 0
                && cp.prefix_len <= screen_ops.len()
                && cp.ops_prefix.len() == cp.prefix_len
                && cp
                    .ops_prefix
                    .iter()
                    .zip(screen_ops[..cp.prefix_len].iter())
                    .all(|(a, b)| op_visual_eq(a, b, frame, frame))
        });
        let keep_existing_checkpoint = restore_cp.is_some_and(|cp| cp.prefix_len >= matched_prefix);
        let target_cp_len = if keep_existing_checkpoint {
            None
        } else if matched_prefix > 0 {
            Some(matched_prefix)
        } else {
            restore_cp.map(|cp| cp.prefix_len)
        };

        let mut st = RenderState::new(
            frame,
            &mut self.text,
            &mut self.diffusion_seed,
            &mut self.override_hash_memo,
        );

        let mut new_checkpoint: Option<PrefixCheckpoint> = None;
        let mut surface: Option<Surface> = None;

        for (pass_idx, pass) in frame.passes.iter().enumerate() {
            let is_last_screen = pass_idx + 1 == frame.passes.len() && matches!(pass.target, PassTarget::Screen);
            if is_last_screen && screen_cacheable {
                let (mut s, start_idx) = if let Some(cp) = restore_cp {
                    st.texture_overrides.clone_from(&cp.texture_overrides);
                    st.override_bases.clone_from(&cp.override_bases);
                    st.text_override_ids.clone_from(&cp.text_override_ids);
                    st.text_composed.clone_from(&cp.text_composed);
                    st.skipped.clone_from(&cp.skipped);
                    st.failed_targets.clone_from(&cp.failed_targets);
                    st.report = cp.report.clone();
                    *st.diffusion_seed = cp.diffusion_seed;
                    (cp.surface.clone(), cp.prefix_len)
                } else {
                    (
                        Surface::new(frame.viewport.width, frame.viewport.height, frame.clear.rgba),
                        0,
                    )
                };
                for (idx, op) in pass.ops.iter().enumerate().skip(start_idx) {
                    draw_op(&mut self.textures, &self.snapshots, frame, op, &mut s, &mut st);
                    let done_len = idx + 1;
                    if let Some(want) = target_cp_len
                        && done_len == want
                    {
                        new_checkpoint = Some(snapshot_checkpoint(
                            done_len,
                            &pass.ops[..done_len],
                            &s,
                            &self.snapshots,
                            &st,
                        ));
                    }
                }
                surface = Some(s);

                continue;
            }

            st.report.passes += 1;
            match &pass.target {
                PassTarget::Texture(target) => {
                    for op in &pass.ops {
                        st.report.ops_total += 1;
                        match op {
                            Op::Image(image) if op.status() == OpStatus::Executable => {
                                match apply_image_op(
                                    &mut self.textures,
                                    &self.snapshots,
                                    frame,
                                    target,
                                    image,
                                    &mut st,
                                    &mut self.image_cache,
                                ) {
                                    Ok(()) => st.report.ops_drawn += 1,
                                    Err(reason) => st.skip_op(op, reason),
                                }
                            }
                            Op::Copy(copy) if op.status() == OpStatus::Executable => {
                                match apply_copy_op(
                                    &mut self.textures,
                                    &mut self.snapshots,
                                    frame,
                                    target,
                                    copy,
                                    &mut st,
                                    self.last_screen.as_deref(),
                                ) {
                                    Ok(()) => st.report.ops_drawn += 1,
                                    Err(reason) => st.skip_op(op, reason),
                                }
                            }
                            _ => {
                                let reason = match op.status() {
                                    OpStatus::Unimplemented(why) => why.to_string(),
                                    OpStatus::Executable => "texture_pass.not_executed".to_string(),
                                };
                                st.skip_op(op, reason);
                            }
                        }
                    }
                }
                PassTarget::Offscreen(id) => {
                    let (width, height) = group_surface_size(frame, id);
                    if width == 0 || height == 0 {
                        for op in &pass.ops {
                            st.report.ops_total += 1;
                            st.skip_op(op, "group.size.zero");
                        }
                        continue;
                    }
                    let clear = pass.clear.unwrap_or(Clear::explicit([0, 0, 0, 0]));
                    let mut s = Surface::new(width, height, clear.rgba);
                    for op in &pass.ops {
                        draw_op(&mut self.textures, &self.snapshots, frame, op, &mut s, &mut st);
                    }
                    st.report.offscreen_passes += 1;
                    st.offscreens.insert(id.clone(), std::sync::Arc::new(s));
                }
                PassTarget::Screen => {
                    let clear = frame.clear;
                    let mut s = Surface::new(frame.viewport.width, frame.viewport.height, clear.rgba);
                    for op in &pass.ops {
                        draw_op(&mut self.textures, &self.snapshots, frame, op, &mut s, &mut st);
                    }
                    surface = Some(s);
                }
            }
        }

        debug_assert_eq!(
            st.report.ops_total,
            st.report.ops_drawn + st.report.skipped_ops_total as usize,
            "every op must be either drawn or skipped exactly once"
        );
        st.report.missing_assets = self.textures.issues();
        let mut final_surface =
            surface.unwrap_or_else(|| Surface::new(frame.viewport.width, frame.viewport.height, frame.clear.rgba));

        if let Some(layout) = frame.text_layout.as_ref()
            && let Some(target) = &layout.target
            && !frame.layers.iter().any(|l| &l.id == target)
        {
            let why = format!("text.layout_target_missing: {}", target.display());
            if !st.report.text_diags.contains(&why) {
                st.report.text_diags.push(why);
                st.report.text_diags.sort();
            }
        }

        for px in final_surface.rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
        let surface = Arc::new(final_surface);
        self.last_screen = Some(Arc::clone(&surface));

        if screen_cacheable {
            let final_report = render_report_snapshot(&st);
            self.screen_cache = Some(ScreenCache {
                viewport_width: frame.viewport.width,
                viewport_height: frame.viewport.height,
                clear: frame.clear,
                filter: Some(frame.filter),
                color_space: frame.color_space,
                non_screen_passes,
                screen_ops,
                checkpoint: if keep_existing_checkpoint {
                    old_checkpoint
                } else {
                    new_checkpoint.or(old_checkpoint)
                },
                final_surface: Some(Arc::clone(&surface)),
                final_report: Some(final_report),
            });
        } else {
            self.screen_cache = None;
        }

        RenderOutput {
            surface,
            report: st.finish(),
        }
    }
}

fn snapshot_checkpoint(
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
        texture_overrides: st.texture_overrides.clone(),
        override_bases: st.override_bases.clone(),
        text_override_ids: st.text_override_ids.clone(),
        text_composed: st.text_composed.clone(),
        skipped: st.skipped.clone(),
        failed_targets: st.failed_targets.clone(),
        report: {
            let mut r = render_report_snapshot(st);
            r.frame = 0;
            r
        },
        diffusion_seed: *st.diffusion_seed,
    }
}

fn render_report_snapshot(st: &RenderState) -> RenderReport {
    let mut report = st.report.clone();
    report.skipped = st
        .skipped
        .iter()
        .map(|((kind, reason, detail, target), count)| crate::core::SkippedOp {
            kind,
            reason: reason.clone(),
            detail: detail.clone(),
            target: target.clone(),
            count: *count,
        })
        .collect();
    report.failed_targets = st.failed_targets.iter().cloned().collect();
    report
}

fn update_report_identity(report: &mut RenderReport, frame: &CompositorFrame) {
    report.frame = frame.frame;
    report.layers = frame.layers.len();
    report.active_layers = frame.layers.len();
    report.visible_layers = frame.layers.iter().filter(|l| l.visible).count();
}

fn frame_cacheable(frame: &CompositorFrame) -> bool {
    if frame
        .passes
        .iter()
        .filter(|p| matches!(p.target, PassTarget::Screen))
        .count()
        != 1
    {
        return false;
    }
    if frame.passes.iter().any(|p| matches!(p.target, PassTarget::Texture(_))) {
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

fn snapshot_non_screen_passes(frame: &CompositorFrame) -> Vec<PassSnapshot> {
    frame.passes[..frame.passes.len().saturating_sub(1)]
        .iter()
        .map(|p| {
            let id = match &p.target {
                PassTarget::Offscreen(id) | PassTarget::Texture(id) => Some(id.clone()),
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

fn non_screen_passes_match(cached: &[PassSnapshot], current: &[PassSnapshot]) -> bool {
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

fn cache_env_matches(cache: &ScreenCache, frame: &CompositorFrame) -> bool {
    cache.viewport_width == frame.viewport.width
        && cache.viewport_height == frame.viewport.height
        && cache.clear == frame.clear
        && cache.filter == Some(frame.filter)
        && cache.color_space == frame.color_space
}

fn common_prefix_len(a: &[Op], b: &[Op], frame: &CompositorFrame) -> usize {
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

fn op_visual_eq(a: &Op, b: &Op, fa: &CompositorFrame, fb: &CompositorFrame) -> bool {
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
