use std::collections::BTreeMap;
use std::sync::Arc;

use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::Op;
use yu_gfx::PassTarget;
use yu_render::core::Surface;

use crate::soft::render::RenderOutput;
use crate::soft::render::Snapshot;
use crate::soft::render::Snapshots;
use crate::soft::render::draw::draw_op;
use crate::soft::render::group_surface_size;
use crate::soft::render::lifecycle::cache::PrefixCheckpoint;
use crate::soft::render::lifecycle::cache::ScreenCache;
use crate::soft::render::lifecycle::cache::cache_env_matches;
use crate::soft::render::lifecycle::cache::common_prefix_len;
use crate::soft::render::lifecycle::cache::frame_cacheable;
use crate::soft::render::lifecycle::cache::non_screen_passes_match;
use crate::soft::render::lifecycle::cache::op_visual_eq;
use crate::soft::render::lifecycle::cache::render_report_snapshot;
use crate::soft::render::lifecycle::cache::snapshot_checkpoint;
use crate::soft::render::lifecycle::cache::snapshot_non_screen_passes;
use crate::soft::render::lifecycle::cache::update_report_identity;
use crate::soft::render::lifecycle::frame_state::RenderState;
use crate::soft::render::lifecycle::prune_snapshots;
use crate::soft::render::share_pixels;
use crate::soft::text::TextComposer;
use crate::soft::texture::TextureStore;

pub struct SoftRenderer {
    pub(crate) textures: TextureStore,
    pub(crate) snapshots: Snapshots,
    pub(crate) last_screen: Option<Arc<Surface>>,
    pub(crate) text: TextComposer,
    pub(crate) diffusion_seed: u32,
    pub(crate) override_hash_memo: std::collections::HashMap<usize, (yu_gfx::WeakPixels, u64)>,
    screen_cache: Option<ScreenCache>,
}

impl SoftRenderer {
    pub fn new(textures: TextureStore) -> Self {
        Self::new_with_tuning(textures, yu_render::core::RenderTuning::default())
    }

    pub fn new_with_tuning(textures: TextureStore, tuning: yu_render::core::RenderTuning) -> Self {
        Self {
            textures,
            snapshots: BTreeMap::new(),
            last_screen: None,
            text: TextComposer::with_tuning(tuning),
            diffusion_seed: 1,
            override_hash_memo: std::collections::HashMap::new(),
            screen_cache: None,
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

    pub fn text_composer(&mut self) -> &mut TextComposer {
        &mut self.text
    }

    pub fn warm_text(&mut self) {
        let _ = self.text.warm();
    }

    pub fn reset(&mut self) {
        self.snapshots.clear();
        self.last_screen = None;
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
        yu_render::core::test_support::begin_frame_for(&mut self.textures, frame);
        prune_snapshots(&mut self.snapshots, frame);
        for (&id, pixels) in &frame.frozen_pixels {
            if !self.snapshots.get(&id).is_some_and(|snapshot| snapshot.matches(pixels)) {
                self.snapshots.insert(id, Snapshot::frozen(pixels));
            }
        }

        let screen_cacheable = frame_cacheable(frame);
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
                    st.texture_overrides = share_pixels(&cp.texture_overrides);
                    st.override_bases.clone_from(&cp.override_bases);
                    st.text_override_ids.clone_from(&cp.text_override_ids);
                    st.text_composed.clone_from(&cp.text_composed);
                    st.skipped.clone_from(&cp.skipped);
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
                frozen_pixels: frame
                    .frozen_pixels
                    .iter()
                    .map(|(id, surface)| (*id, surface.shared(yu_gfx::HoldKind::LiveSurface)))
                    .collect(),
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
