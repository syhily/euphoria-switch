use std::collections::BTreeMap;
use std::rc::Rc;
use std::sync::Arc;

use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::OpStatus;
use yu_gfx::PassTarget;

use crate::core::ImageCacheKey;
use crate::core::Surface;
use crate::soft::render::Op;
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

pub struct SoftRenderer {
    pub(crate) textures: TextureStore,
    pub(crate) snapshots: Snapshots,

    pub(crate) last_screen: Option<Arc<Surface>>,

    pub(crate) image_cache: BTreeMap<ImageCacheKey, Rc<Texture>>,

    pub(crate) text: TextComposer,

    pub(crate) diffusion_seed: u32,

    pub(crate) override_hash_memo: std::collections::HashMap<usize, (std::rc::Weak<Texture>, u64)>,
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

    pub fn with_text_source(mut self, source: yu_font::FontSource) -> Self {
        self.text = TextComposer::with_source(source);
        self
    }

    pub fn text_composer(&mut self) -> &mut TextComposer {
        &mut self.text
    }

    pub fn warm_text(&mut self) {
        let _ = self.text.warm();
    }

    #[must_use]
    pub fn font_summary(&self) -> Option<&str> {
        self.text.source_summary()
    }

    #[must_use]
    pub fn glyph_cache_stats(&self) -> Option<yu_font::CacheStats> {
        self.text.glyph_cache_stats()
    }

    pub fn set_force_font(&mut self, family: Option<String>) {
        self.text.set_force_font(family);
    }

    pub fn reset(&mut self) {
        self.snapshots.clear();
        self.last_screen = None;
        self.image_cache.clear();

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
        let mut st = RenderState::new(
            frame,
            &mut self.text,
            &mut self.diffusion_seed,
            &mut self.override_hash_memo,
        );
        let mut screen: Option<Surface> = None;

        for pass in &frame.passes {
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
                    let mut surface = Surface::new(width, height, clear.rgba);
                    for op in &pass.ops {
                        draw_op(&mut self.textures, &self.snapshots, frame, op, &mut surface, &mut st);
                    }
                    st.report.offscreen_passes += 1;

                    st.offscreens.insert(id.clone(), std::sync::Arc::new(surface));
                }
                PassTarget::Screen => {
                    let clear = frame.clear;
                    let mut surface = Surface::new(frame.viewport.width, frame.viewport.height, clear.rgba);
                    for op in &pass.ops {
                        draw_op(&mut self.textures, &self.snapshots, frame, op, &mut surface, &mut st);
                    }
                    screen = Some(surface);
                }
            }
        }

        debug_assert_eq!(
            st.report.ops_total,
            st.report.ops_drawn + st.report.skipped_ops_total as usize,
            "every op must be either drawn or skipped exactly once"
        );
        st.report.missing_assets = self.textures.issues();
        let mut surface =
            screen.unwrap_or_else(|| Surface::new(frame.viewport.width, frame.viewport.height, frame.clear.rgba));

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

        for px in surface.rgba.chunks_exact_mut(4) {
            px[3] = 255;
        }
        let surface = Arc::new(surface);
        self.last_screen = Some(Arc::clone(&surface));
        RenderOutput {
            surface,
            report: st.finish(),
        }
    }
}
