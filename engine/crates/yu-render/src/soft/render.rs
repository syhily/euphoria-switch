use std::collections::{BTreeMap, BTreeSet};
use std::rc::Rc;
use std::sync::Arc;

use yu_gfx::surface::composite::{blend_pixel_shader, layer_alpha, mul255};
use yu_gfx::surface::kernels::RowKernel;
use yu_gfx::{
    BlendMode, Clear, CompositorFrame, CopyId, CopyOp, CopySource, FilterMode, ImageAction,
    ImageOp, ImageTargetBase, Layer, LayerId, Op, OpStatus, PassTarget, ScreenSnapshot, TextDraw,
    TextureRef,
};

use crate::core::{
    blit, ImageCacheKey, ImageOpSig, ImageSource, RenderReport, SizeSource, SkippedOp, Surface,
    SOLID_BLACK_PX, SOLID_EMPTY,
};
use crate::soft::imageop::{
    apply_horizontal, apply_meido, apply_rect_paint, apply_resize, apply_reverse, apply_trim,
    apply_vertical,
};
use crate::soft::text::{
    layer_base, layer_base_dims, text_base_key, texture_content_hash, TextComposer, TextPaintStats,
};
use crate::soft::texture::{Texture, TextureStore};

#[derive(Clone, Debug)]
pub struct RenderOutput {
    pub surface: Arc<Surface>,
    pub report: RenderReport,
}

pub(crate) enum Snapshot {
    Ready(Arc<Surface>),
    Pending {
        canvas: yu_gfx::SizeU32,
        pixels: std::cell::LazyCell<Arc<Surface>, Box<dyn FnOnce() -> Arc<Surface>>>,
    },
}

impl Snapshot {
    fn frozen(surface: &yu_gfx::FrozenSurface) -> Self {
        if surface.pending_depth() == 0 {
            return Self::Ready(Arc::new(Surface::from_frozen(surface)));
        }
        let input = surface.clone();
        Self::Pending {
            canvas: input.canvas(),
            pixels: std::cell::LazyCell::new(Box::new(move || {
                Arc::new(Surface::from_frozen(&input))
            })),
        }
    }

    pub(super) fn dimensions(&self) -> (u32, u32) {
        match self {
            Self::Ready(surface) => (surface.width, surface.height),
            Self::Pending { canvas, .. } => (canvas.width, canvas.height),
        }
    }

    fn resolve(&self) -> &Arc<Surface> {
        match self {
            Self::Ready(surface) => surface,
            Self::Pending { pixels, .. } => pixels,
        }
    }
}

impl std::ops::Deref for Snapshot {
    type Target = Surface;
    fn deref(&self) -> &Surface {
        self.resolve()
    }
}

pub(crate) type Snapshots = BTreeMap<CopyId, Snapshot>;

pub struct SoftRenderer {
    textures: TextureStore,
    snapshots: Snapshots,

    last_screen: Option<Arc<Surface>>,

    image_cache: BTreeMap<ImageCacheKey, Rc<Texture>>,

    text: TextComposer,

    diffusion_seed: u32,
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

    #[must_use]
    pub fn force_font(&self) -> Option<&str> {
        self.text.force_font()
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
        self.snapshots
            .get(&id)
            .map(|entry| entry.resolve().as_ref())
    }

    pub fn snapshot_surface_arc(&self, id: CopyId) -> Option<Arc<Surface>> {
        self.snapshots.get(&id).map(|entry| entry.resolve().clone())
    }

    pub fn render_frame(&mut self, frame: &CompositorFrame) -> RenderOutput {
        self.textures.begin_frame_for(frame);
        prune_snapshots(&mut self.snapshots, frame);
        for (&id, pixels) in &frame.frozen_pixels {
            self.snapshots
                .entry(id)
                .or_insert_with(|| Snapshot::frozen(pixels));
        }
        let mut st = RenderState::new(frame, &mut self.text, &mut self.diffusion_seed);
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
                        draw_op(
                            &mut self.textures,
                            &self.snapshots,
                            frame,
                            op,
                            &mut surface,
                            &mut st,
                        );
                    }
                    st.report.offscreen_passes += 1;

                    // the canvas keeps the alpha bytes the kernels wrote: the engine's set
                    // canvas is zeroed and job 0x65 blends all four bytes by the layer alpha
                    st.offscreens.insert(id.clone(), surface);
                }
                PassTarget::Screen => {
                    let clear = frame.clear;
                    let mut surface =
                        Surface::new(frame.viewport.width, frame.viewport.height, clear.rgba);
                    for op in &pass.ops {
                        draw_op(
                            &mut self.textures,
                            &self.snapshots,
                            frame,
                            op,
                            &mut surface,
                            &mut st,
                        );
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
        let mut surface = screen.unwrap_or_else(|| {
            Surface::new(
                frame.viewport.width,
                frame.viewport.height,
                frame.clear.rgba,
            )
        });

        if let Some(layout) = frame.text_layout.as_ref() {
            if let Some(target) = &layout.target {
                if !frame.layers.iter().any(|l| &l.id == target) {
                    let why = format!("text.layout_target_missing: {}", target.display());
                    if !st.report.text_diags.contains(&why) {
                        st.report.text_diags.push(why);
                        st.report.text_diags.sort();
                    }
                }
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

fn prune_snapshots(snapshots: &mut Snapshots, frame: &CompositorFrame) {
    if snapshots.is_empty() {
        return;
    }
    let mut live: std::collections::BTreeSet<_> = frame.frozen_pixels.keys().copied().collect();
    for layer in &frame.layers {
        if let TextureRef::Snapshot(id) = &layer.texture {
            live.insert(*id);
        }
    }
    for pass in &frame.passes {
        for op in &pass.ops {
            if let Op::Copy(copy) = op {
                live.insert(copy.id);

                if let Some(TextureRef::Snapshot(id)) = &copy.source_texture {
                    live.insert(*id);
                }
            }
        }
    }

    for snapshot in frame.screen_snapshots.values() {
        live.extend(snapshot.snapshot_textures.iter().copied());
    }
    snapshots.retain(|id, _| live.contains(id));
}

fn apply_image_op(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    pass_target: &LayerId,
    image: &ImageOp,
    st: &mut RenderState,
    image_cache: &mut BTreeMap<ImageCacheKey, Rc<Texture>>,
) -> Result<(), String> {
    let target = image.target.as_ref().unwrap_or(&image.source);
    if target != pass_target {
        return Err("gfx.imageop.target.mismatch".to_string());
    }

    let target_fallback = if target == &image.source {
        image.source_texture.as_ref()
    } else {
        None
    };

    let command_base = image
        .target_base
        .as_ref()
        .map(|base| base.texture.clone())
        .or_else(|| {
            if target == &image.source {
                image.source_texture.clone()
            } else {
                None
            }
        });
    if let Some(base) = command_base {
        if st
            .override_bases
            .get(target)
            .is_some_and(|prev| prev != &base)
        {
            st.texture_overrides.remove(target);
        }
        st.override_bases.insert(target.clone(), base);
    } else {
        st.override_bases.remove(target);
    }

    if image.action.is_layer_composite() {
        let dx = image.x.map_or(0, |v| v.round() as i64);
        let dy = image.y.map_or(0, |v| v.round() as i64);

        let upper = image_source_surface(
            textures,
            snapshots,
            frame,
            st,
            &image.source,
            image.source_texture.as_ref(),
            &image.texts,
            image.texts_signature,
        )?;
        let mut lower = match st.texture_overrides.remove(target) {
            Some(t) => Rc::try_unwrap(t).unwrap_or_else(|rc| (*rc).clone()),
            None => base_texture(
                textures,
                snapshots,
                frame,
                target,
                target_fallback,
                image.target_base.as_ref(),
                None,
            )?,
        };
        let upper = crate::soft::texture::Texture {
            width: upper.width,
            height: upper.height,
            rgba: upper.rgba,
        };

        let src_layer_alpha = u32::from(image.source_alpha.clamp(0, 256) as u16);
        let dst_layer_alpha = u32::from(image.target_alpha.clamp(0, 256) as u16);
        match &image.action {
            ImageAction::Merge => crate::soft::imagefilters::apply_merge_at_layers(
                &mut lower,
                &upper,
                false,
                dx,
                dy,
                src_layer_alpha,
                256,
            ),
            ImageAction::Merge2 => crate::soft::imagefilters::apply_merge_at_layers(
                &mut lower,
                &upper,
                true,
                dx,
                dy,
                src_layer_alpha,
                dst_layer_alpha,
            ),
            ImageAction::Other("xor") => {
                crate::soft::imagefilters::apply_bitwise_at(&mut lower, &upper, true, dx, dy)
            }
            ImageAction::Other("and") => {
                crate::soft::imagefilters::apply_bitwise_at(&mut lower, &upper, false, dx, dy)
            }

            ImageAction::Other("mask_alpha") => {
                if lower.width != upper.width || lower.height != upper.height {
                    return Err("gfx.mask.size.mismatch".to_string());
                }
                for i in 0..(lower.width as usize * lower.height as usize) {
                    lower.rgba[i * 4 + 3] = upper.rgba[i * 4 + 2];
                }
            }
            _ => return Err("gfx.imageop.unsupported".to_string()),
        }
        st.texture_overrides.insert(target.clone(), Rc::new(lower));
        return Ok(());
    }

    let region = if matches!(
        &image.action,
        ImageAction::Other("transition" | "transition2")
    ) {
        None
    } else {
        match (image.x, image.y, image.x2, image.y2) {
            (Some(x), Some(y), Some(x2), Some(y2)) => Some((
                x.round() as i64,
                y.round() as i64,
                x2.round() as i64,
                y2.round() as i64,
            )),
            (None, None, None, None) => None,
            _ => return Err("gfx.imageop.region.partial".to_string()),
        }
    };
    if image.action.is_scale() {
        let (Some(dw), Some(dh)) = (image.sx, image.sy) else {
            return Err("gfx.imageop.size.missing".to_string());
        };

        if dw <= 0.0 || dh <= 0.0 {
            return Ok(());
        }

        let (dw, dh) = (dw.round() as u32, dh.round() as u32);
        let layer = frame
            .layers
            .iter()
            .find(|layer| layer.id == image.source)
            .ok_or_else(|| "gfx.copy.source.missing".to_string())?;
        let source_key =
            if st.texture_overrides.contains_key(&image.source) || !image.texts.is_empty() {
                None
            } else {
                match &layer.texture {
                    TextureRef::Asset(key) => Some(SizeSource::Asset(key.clone())),
                    TextureRef::SolidBlack1x1 => Some(SizeSource::Solid),
                    TextureRef::Snapshot(id) => Some(SizeSource::Snapshot(id.0)),
                    TextureRef::Movie { asset, frame } => Some(SizeSource::Movie {
                        asset: asset.clone(),
                        frame: *frame,
                    }),
                    _ => None,
                }
            };
        let key = source_key.as_ref().map(|source| ImageCacheKey {
            source: source.clone(),
            op: ImageOpSig::Size {
                bilinear: image.action.is_bilinear_scale(),
                width: dw,
                height: dh,
            },
            region,
        });
        if let Some(key) = &key {
            if let Some(hit) = image_cache.get(key) {
                st.texture_overrides.insert(target.clone(), hit.clone());
                return Ok(());
            }
        }

        let source = image_source_surface(
            textures,
            snapshots,
            frame,
            st,
            &image.source,
            image.source_texture.as_ref(),
            &image.texts,
            image.texts_signature,
        )?;
        if region.is_none() {
            let texture = crate::soft::texture::Texture {
                width: source.width,
                height: source.height,
                rgba: source.rgba,
            };
            let shared = Rc::new(texture);
            if let Some(key) = key {
                image_cache.insert(key, shared.clone());
            }
            st.texture_overrides.insert(target.clone(), shared);
            return Ok(());
        }
        let source = crate::soft::texture::Texture {
            width: source.width,
            height: source.height,
            rgba: source.rgba,
        };
        let scaled = Rc::new(if image.region_from_fixed {
            let hundredths = |value: f64| (value * 100.0).round() as i64;
            crate::core::scale_region_hundredths(
                &source,
                dw,
                dh,
                [
                    hundredths(image.x.unwrap_or(0.0)),
                    hundredths(image.y.unwrap_or(0.0)),
                    hundredths(image.x2.unwrap_or(0.0)),
                    hundredths(image.y2.unwrap_or(0.0)),
                ],
                yu_gfx::ScaleProfile::default(),
            )
        } else {
            crate::core::scale_region(&source, dw, dh, region, image.action.is_bilinear_scale())
        });
        if let Some(key) = key {
            image_cache.insert(key, scaled.clone());
        }
        st.texture_overrides.insert(target.clone(), scaled);
        return Ok(());
    }

    if matches!(
        image.action,
        ImageAction::Reverse | ImageAction::Horizontal | ImageAction::Vertical
    ) {
        if let Some(src) = st.texture_overrides.get(&image.source) {
            let mut texture = (**src).clone();
            match image.action {
                ImageAction::Reverse => apply_reverse(&mut texture),
                ImageAction::Vertical => apply_vertical(&mut texture),
                _ => apply_horizontal(&mut texture),
            }
            st.texture_overrides
                .insert(target.clone(), Rc::new(texture));
            return Ok(());
        }
        if let Some(layer) = frame.layers.iter().find(|l| l.id == image.source) {
            let sig = match image.action {
                ImageAction::Reverse => ImageOpSig::Reverse,
                ImageAction::Vertical => ImageOpSig::Vertical,
                _ => ImageOpSig::Horizontal,
            };
            let source_id = match &layer.texture {
                TextureRef::Asset(key) => Some(ImageSource::Asset(key.clone())),
                TextureRef::SolidBlack1x1 => Some(ImageSource::Solid),
                TextureRef::Snapshot(id) => Some(ImageSource::Snapshot(id.0)),
                TextureRef::Movie { asset, frame } => Some(ImageSource::Movie {
                    asset: asset.clone(),
                    frame: *frame,
                }),
                _ => None,
            };
            let key = source_id.map(|source| ImageCacheKey {
                source,
                op: sig,
                region: None,
            });
            if let Some(key) = &key {
                if let Some(hit) = image_cache.get(key) {
                    st.texture_overrides.insert(target.clone(), hit.clone());
                    return Ok(());
                }
            }
            let mut texture = base_texture(
                textures,
                snapshots,
                frame,
                target,
                target_fallback,
                image.target_base.as_ref(),
                None,
            )?;
            match image.action {
                ImageAction::Reverse => apply_reverse(&mut texture),
                ImageAction::Vertical => apply_vertical(&mut texture),
                _ => apply_horizontal(&mut texture),
            }
            let shared = Rc::new(texture);
            if let Some(key) = key {
                image_cache.insert(key, shared.clone());
            }
            st.texture_overrides.insert(target.clone(), shared);
            return Ok(());
        }
    }

    if matches!(&image.action, ImageAction::Other("transition"))
        && image.x.is_none()
        && image.y.is_none()
    {
        let from_id = &image.source;
        let to_id = image
            .source2
            .as_ref()
            .ok_or_else(|| "gfx.imageop.source.missing".to_string())?;
        let from = image_source_surface(
            textures,
            snapshots,
            frame,
            st,
            from_id,
            image.source_texture.as_ref(),
            &image.texts,
            image.texts_signature,
        )?;
        let to = layer_surface(textures, snapshots, frame, to_id, st, None)?;
        let blend = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);

        let size = match st.texture_overrides.get(target) {
            Some(texture) => Some((texture.width, texture.height)),
            None => base_texture(
                textures,
                snapshots,
                frame,
                target,
                target_fallback,
                image.target_base.as_ref(),
                None,
            )
            .ok()
            .map(|base| (base.width, base.height)),
        };
        let blended = crate::soft::imageop::blend_transition(
            &crate::soft::texture::Texture {
                width: from.width,
                height: from.height,
                rgba: from.rgba,
            },
            &crate::soft::texture::Texture {
                width: to.width,
                height: to.height,
                rgba: to.rgba,
            },
            blend,
            size,
        );
        st.texture_overrides
            .insert(target.clone(), Rc::new(blended));
        return Ok(());
    }
    if matches!(
        &image.action,
        ImageAction::Other("transition" | "transition2")
    ) {
        let from_id = &image.source;
        let to_id = image
            .source2
            .as_ref()
            .ok_or_else(|| "gfx.imageop.source.missing".to_string())?;
        let is_t2 = matches!(&image.action, ImageAction::Other("transition2"));
        let mask_id = if is_t2 {
            Some(
                image
                    .source3
                    .as_ref()
                    .ok_or_else(|| "gfx.imageop.source.missing".to_string())?,
            )
        } else {
            None
        };
        let from = image_source_surface(
            textures,
            snapshots,
            frame,
            st,
            from_id,
            image.source_texture.as_ref(),
            &image.texts,
            image.texts_signature,
        )?;
        let to = layer_surface(textures, snapshots, frame, to_id, st, None)?;
        let from = crate::soft::texture::Texture {
            width: from.width,
            height: from.height,
            rgba: from.rgba,
        };
        let to = crate::soft::texture::Texture {
            width: to.width,
            height: to.height,
            rgba: to.rgba,
        };

        let target_is_source =
            target == from_id || target == to_id || mask_id.is_some_and(|id| target == id);
        let base = if target_is_source {
            match st.texture_overrides.get(target) {
                Some(texture) => (**texture).clone(),
                None => base_texture(
                    textures,
                    snapshots,
                    frame,
                    target,
                    target_fallback,
                    image.target_base.as_ref(),
                    None,
                )?,
            }
        } else {
            match st.texture_overrides.remove(target) {
                Some(texture) => Rc::try_unwrap(texture).unwrap_or_else(|rc| (*rc).clone()),
                None => base_texture(
                    textures,
                    snapshots,
                    frame,
                    target,
                    target_fallback,
                    image.target_base.as_ref(),
                    None,
                )?,
            }
        };
        let dx = image.x.map_or(0, |v| v.round() as i64);
        let dy = image.y.map_or(0, |v| v.round() as i64);
        let out = if let Some(mask_id) = mask_id {
            let mask = layer_surface(textures, snapshots, frame, mask_id, st, None)?;
            let mask = crate::soft::texture::Texture {
                width: mask.width,
                height: mask.height,
                rgba: mask.rgba,
            };
            let set = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
            let set2 = image.set2.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
            crate::soft::imageop::transition2_into(base, &from, &to, &mask, dx, dy, set, set2)
        } else {
            let blend = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
            crate::soft::imageop::transition_into(base, &from, &to, dx, dy, blend)
        };
        st.texture_overrides.insert(target.clone(), Rc::new(out));
        return Ok(());
    }

    let filter_from_source = image.target.as_ref().is_some_and(|t| t != &image.source)
        && image.action.is_in_place_filter();
    let texture = if filter_from_source {
        match st.texture_overrides.get(&image.source) {
            Some(texture) => (**texture).clone(),
            None => base_texture(
                textures,
                snapshots,
                frame,
                &image.source,
                image.source_texture.as_ref(),
                None,
                image.resize_base,
            )?,
        }
    } else {
        match st.texture_overrides.remove(target) {
            Some(texture) => Rc::try_unwrap(texture).unwrap_or_else(|rc| (*rc).clone()),
            None => base_texture(
                textures,
                snapshots,
                frame,
                target,
                target_fallback,
                image.target_base.as_ref(),
                image.resize_base,
            )?,
        }
    };
    let mut texture = texture;
    if filter_from_source
        && !image.texts.is_empty()
        && !st.text_override_ids.contains(&image.source)
    {
        let base_key =
            source_text_base_key(frame, st, &image.source, image.source_texture.as_ref());
        let composed = compose_source_texts(
            textures,
            st,
            &image.source,
            texture,
            base_key,
            &image.texts,
            image.texts_signature,
        )?;
        texture = (*composed).clone();
    }
    match image.action {
        ImageAction::RectPaint | ImageAction::RectPaint2 | ImageAction::RectPaint3 => {
            let Some(set) = image.set.as_ref().and_then(|v| v.as_int()) else {
                return Err("gfx.imageop.set.missing".to_string());
            };
            apply_rect_paint(&mut texture, image.action.clone(), set, region)?;
        }
        ImageAction::Reverse => {
            if region.is_some() {
                return Err("gfx.imageop.region.unsupported".to_string());
            }
            apply_reverse(&mut texture);
        }
        ImageAction::Horizontal => {
            if region.is_some() {
                return Err("gfx.imageop.region.unsupported".to_string());
            }
            apply_horizontal(&mut texture);
        }
        ImageAction::Vertical => {
            if region.is_some() {
                return Err("gfx.imageop.region.unsupported".to_string());
            }
            apply_vertical(&mut texture);
        }
        ImageAction::Resize => {
            let (x, y, x2, y2) = (
                image.x.unwrap_or(0.0).round() as i64,
                image.y.unwrap_or(0.0).round() as i64,
                image.x2.unwrap_or(0.0).round() as i64,
                image.y2.unwrap_or(0.0).round() as i64,
            );
            apply_resize(&mut texture, x, y, x2, y2)?;
        }
        ImageAction::Trim => {
            let set = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
            apply_trim(&mut texture, set);
        }
        ImageAction::Other("meido") => {
            let Some(set) = image.set.as_ref().and_then(|v| v.as_int()) else {
                return Err("gfx.imageop.set.missing".to_string());
            };
            apply_meido(&mut texture, set);
        }
        ImageAction::Rotation => {
            let deg = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
            if filter_from_source {
                let source = texture;
                let mut target = base_texture(
                    textures,
                    snapshots,
                    frame,
                    target,
                    target_fallback,
                    image.target_base.as_ref(),
                    image.resize_base,
                )?;
                yu_gfx::surface::rotation::apply(&source, &mut target, deg);
                texture = target;
            } else {
                texture = yu_gfx::surface::rotation::apply_new(&texture, deg);
            }
        }
        ImageAction::Other(
            name @ ("saido" | "akarusa" | "mono" | "mosaic" | "blur" | "diffusion" | "whirlpool"
            | "raster" | "raster2" | "raster3" | "blur2" | "blur3" | "blur4" | "blur5"
            | "blur6" | "rotation2"),
        ) => {
            let set = image.set.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
            let set2 = image.set2.as_ref().and_then(|v| v.as_int()).unwrap_or(0);
            match name {
                "saido" => crate::soft::imagefilters::apply_saido(&mut texture, set),
                "akarusa" => crate::soft::imagefilters::apply_akarusa(&mut texture, set),
                "mono" => crate::soft::imagefilters::apply_mono(&mut texture, set),
                "mosaic" => crate::soft::imagefilters::apply_mosaic(&mut texture, set),

                "blur" | "blur4" => {
                    crate::soft::imagefilters::apply_blur(
                        &mut texture,
                        set.max(1),
                        image.alpha_aware,
                    );
                }
                "blur2" => crate::soft::imagefilters::apply_blur_h(
                    &mut texture,
                    set.max(1),
                    image.alpha_aware,
                ),
                "blur3" => crate::soft::imagefilters::apply_blur_v(
                    &mut texture,
                    set.max(1),
                    image.alpha_aware,
                ),
                "blur5" => {
                    crate::soft::imagefilters::apply_blur_alpha_mask(&mut texture, set.max(1))
                }
                "blur6" => {
                    if image.alpha_aware {
                        crate::soft::imagefilters::apply_blur_alpha_mask(&mut texture, set.max(1))
                    } else {
                        crate::soft::imagefilters::apply_blur(&mut texture, set.max(1), false)
                    }
                }
                "diffusion" => {
                    crate::soft::imagefilters::apply_diffusion(&mut texture, set, st.diffusion_seed)
                }
                "whirlpool" => crate::soft::imagefilters::apply_whirlpool(&mut texture, set),

                "raster" => crate::soft::imagefilters::apply_raster(
                    &mut texture,
                    set,
                    set2,
                    crate::soft::imagefilters::RasterAxis::Horizontal,
                ),
                "raster2" => crate::soft::imagefilters::apply_raster(
                    &mut texture,
                    set,
                    set2,
                    crate::soft::imagefilters::RasterAxis::Vertical,
                ),
                "raster3" => crate::soft::imagefilters::apply_raster(
                    &mut texture,
                    set,
                    set2,
                    crate::soft::imagefilters::RasterAxis::Both,
                ),

                "rotation2" => crate::soft::imagefilters::apply_rotation(&mut texture, set),
                _ => return Err("gfx.imageop.unsupported".to_string()),
            }
        }
        ImageAction::Other("sepia") => crate::soft::imagefilters::apply_sepia(&mut texture),
        _ => return Err("gfx.imageop.unsupported".to_string()),
    }
    st.texture_overrides
        .insert(target.clone(), Rc::new(texture));
    Ok(())
}

#[allow(clippy::too_many_arguments)]
fn apply_copy_op(
    textures: &mut TextureStore,
    snapshots: &mut Snapshots,
    frame: &CompositorFrame,
    pass_target: &LayerId,
    copy: &CopyOp,
    st: &mut RenderState,
    last_screen: Option<&Surface>,
) -> Result<(), String> {
    if &copy.dest != pass_target {
        return Err("gfx.copy.target.mismatch".to_string());
    }
    if snapshots.contains_key(&copy.id) {
        return Ok(());
    }

    let source = match &copy.source {
        CopySource::Screen(_) => {
            if let Some(snapshot) = frame.screen_snapshots.get(&copy.id) {
                compose_screen_snapshot(textures, snapshots, frame, snapshot, st)?
            } else {
                match last_screen {
                    Some(surface) => surface.clone(),
                    None => Surface::new(
                        frame.viewport.width,
                        frame.viewport.height,
                        frame.clear.rgba,
                    ),
                }
            }
        }
        CopySource::Group(id) => compose_group(textures, snapshots, frame, id, st)?,
        CopySource::Layer(_) if copy.has_frozen_empty_source() => Surface::new(1, 1, SOLID_EMPTY),
        CopySource::Layer(id) => {
            let mut surface = match layer_surface(
                textures,
                snapshots,
                frame,
                id,
                st,
                copy.source_texture.as_ref(),
            ) {
                Err(reason)
                    if copy.blank_if_source_missing
                        && copy.texts.is_empty()
                        && matches!(copy.source_texture, Some(TextureRef::Asset(_)))
                        && reason == crate::core::texture::code::MISSING =>
                {
                    Surface::new(1, 1, SOLID_EMPTY)
                }
                result => result?,
            };
            if !copy.texts.is_empty() {
                compose_copy_texts(textures, &mut surface, copy, st);
            }
            surface
        }
    };

    let (x0, y0, x1, y1) = copy.region.resolve(source.width, source.height);

    let (width, height) = copy
        .output_size(source.width, source.height)
        .ok_or_else(|| "gfx.copy.region.too_large".to_string())?;
    let mut surface = Surface::new(width, height, [0, 0, 0, 0]);
    blit(&source, &mut surface, x0, y0, x1, y1);
    snapshots.insert(copy.id, Snapshot::Ready(Arc::new(surface)));
    Ok(())
}

fn compose_copy_texts(
    textures: &mut TextureStore,
    surface: &mut Surface,
    copy: &CopyOp,
    st: &mut RenderState,
) {
    let base = Texture {
        width: surface.width,
        height: surface.height,
        rgba: std::mem::take(&mut surface.rgba),
    };
    let refs: Vec<&TextDraw> = copy.texts.iter().collect();
    let images = text_images_for_draws(textures, &refs);
    let (composed, stats) = st
        .text
        .compose_layer_assets(&base, &copy.texts, None, &images);
    merge_text_stats(&mut st.report, stats);
    if let Some(texture) = composed {
        surface.width = texture.width;
        surface.height = texture.height;
        surface.rgba = texture.rgba;
    } else {
        surface.rgba = base.rgba;
    }
}

fn compose_screen_snapshot(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    snapshot: &ScreenSnapshot,
    st: &mut RenderState,
) -> Result<Surface, String> {
    let mut snap_frame = CompositorFrame::new(frame.frame, frame.viewport);
    snap_frame.dx_mode = frame.dx_mode;
    snap_frame.clear = frame.clear;
    snap_frame.color_space = frame.color_space;
    snap_frame.filter = frame.filter;
    snap_frame.image_probe_order = frame.image_probe_order.clone();
    snap_frame.layers = snapshot.layers.clone();
    snap_frame.passes = snapshot.passes.clone();
    snap_frame.text_draws = snapshot.text_draws.clone();
    snap_frame.text_revisions = snapshot.text_revisions.clone();
    snap_frame.text_layout = snapshot.text_layout.clone();

    let saved_offscreens = std::mem::take(&mut st.offscreens);
    let saved_overrides = std::mem::take(&mut st.texture_overrides);
    let saved_bases = std::mem::take(&mut st.override_bases);
    let saved_text_ids = std::mem::take(&mut st.text_override_ids);
    let saved_composed = std::mem::take(&mut st.text_composed);
    let saved_report = st.report.clone();
    let saved_skipped = st.skipped.clone();

    st.texture_overrides = {
        let mut filtered = std::collections::BTreeMap::new();
        for (id, texture) in &saved_overrides {
            let Some(snap_layer) = snapshot.layers.iter().find(|layer| &layer.id == id) else {
                continue;
            };
            let replaced = frame
                .layers
                .iter()
                .find(|live| &live.id == id)
                .is_some_and(|live| live.texture != snap_layer.texture);
            if !replaced {
                filtered.insert(id.clone(), texture.clone());
            }
        }
        filtered
    };
    st.override_bases = {
        let mut filtered = std::collections::BTreeMap::new();
        for (id, base) in &saved_bases {
            let Some(snap_layer) = snapshot.layers.iter().find(|layer| &layer.id == id) else {
                continue;
            };
            let replaced = frame
                .layers
                .iter()
                .find(|live| &live.id == id)
                .is_some_and(|live| live.texture != snap_layer.texture);
            if !replaced {
                filtered.insert(id.clone(), base.clone());
            }
        }
        filtered
    };

    let result = (|| {
        for pass in &snap_frame.passes {
            let PassTarget::Offscreen(id) = &pass.target else {
                continue;
            };
            let (width, height) = group_surface_size(&snap_frame, id);
            if width == 0 || height == 0 {
                continue;
            }
            let clear = pass.clear.unwrap_or(Clear::explicit([0, 0, 0, 0]));
            let mut surface = Surface::new(width, height, clear.rgba);
            for op in &pass.ops {
                draw_op(textures, snapshots, &snap_frame, op, &mut surface, st);
            }
            st.offscreens.insert(id.clone(), surface);
        }
        let screen_pass = snap_frame
            .passes
            .iter()
            .find(|pass| matches!(pass.target, PassTarget::Screen))
            .ok_or_else(|| "gfx.copy.screen_snapshot.pass_missing".to_string())?;
        let mut surface = Surface::new(
            frame.viewport.width,
            frame.viewport.height,
            frame.clear.rgba,
        );
        for op in &screen_pass.ops {
            draw_op(textures, snapshots, &snap_frame, op, &mut surface, st);
        }
        Ok(surface)
    })();

    st.offscreens = saved_offscreens;
    st.texture_overrides = saved_overrides;
    st.override_bases = saved_bases;
    st.text_override_ids = saved_text_ids;
    st.text_composed = saved_composed;
    st.report = saved_report;
    st.skipped = saved_skipped;
    result
}

fn compose_group(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    id: &LayerId,
    st: &mut RenderState,
) -> Result<Surface, String> {
    if let Some(surface) = st.offscreens.get(id) {
        return Ok(surface.clone());
    }
    let pass = frame
        .passes
        .iter()
        .find(|pass| matches!(&pass.target, PassTarget::Offscreen(target) if target == id))
        .ok_or_else(|| "gfx.copy.source.offscreen_missing".to_string())?;
    let (width, height) = group_surface_size(frame, id);
    if width == 0 || height == 0 {
        return Err("group.size.zero".to_string());
    }
    let clear = pass.clear.unwrap_or(Clear::explicit([0, 0, 0, 0]));
    let mut surface = Surface::new(width, height, clear.rgba);

    let report = st.report.clone();
    let skipped = st.skipped.clone();
    for op in &pass.ops {
        draw_op(textures, snapshots, frame, op, &mut surface, st);
    }
    st.report = report;
    st.skipped = skipped;
    Ok(surface)
}

fn solid_fill_texture(layer: Option<&Layer>) -> Texture {
    solid_fill_texture_with(
        layer.and_then(|layer| layer.fill),
        layer
            .and_then(|layer| layer.image_size())
            .map(|size| (size.width, size.height)),
    )
}

fn solid_fill_texture_with(fill: Option<[u8; 4]>, size: Option<(u32, u32)>) -> Texture {
    let px = fill.unwrap_or(SOLID_EMPTY);
    match size {
        Some((width, height)) if width > 0 && height > 0 => Texture {
            width,
            height,
            rgba: px.repeat((width as usize) * (height as usize)),
        },
        _ => Texture {
            width: 1,
            height: 1,
            rgba: px.to_vec(),
        },
    }
}

#[allow(clippy::too_many_arguments)]
fn image_source_surface(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    st: &mut RenderState,
    id: &LayerId,
    fallback: Option<&TextureRef>,
    texts: &[yu_gfx::TextDraw],
    texts_signature: u64,
) -> Result<Surface, String> {
    let surface = layer_surface(textures, snapshots, frame, id, st, fallback)?;
    if texts.is_empty() {
        return Ok(surface);
    }
    let base_key = source_text_base_key(frame, st, id, fallback);
    let base = Texture {
        width: surface.width,
        height: surface.height,
        rgba: surface.rgba,
    };
    let composed = compose_source_texts(textures, st, id, base, base_key, texts, texts_signature)?;
    Ok(Surface::from_texture(composed.as_ref()))
}

fn source_text_base_key(
    frame: &CompositorFrame,
    st: &RenderState,
    id: &LayerId,
    fallback: Option<&TextureRef>,
) -> u64 {
    let layer = frame.layers.iter().find(|layer| &layer.id == id);
    let texture = match (layer, fallback) {
        (Some(layer), Some(fallback)) if layer.texture != *fallback => Some(fallback),
        (Some(layer), _) => Some(&layer.texture),
        (None, fallback) => fallback,
    };
    let Some(texture) = texture else {
        return 0;
    };
    let override_hash = st
        .texture_overrides
        .get(id)
        .filter(|_| !st.text_override_ids.contains(id))
        .map(|texture| crate::core::text::texture_content_hash(texture))
        .or_else(|| {
            layer.and_then(|layer| layer.fill).map(|px| {
                let mut h = 0xcbf2_9ce4_8422_2325u64;
                for b in px {
                    h ^= u64::from(b);
                    h = h.wrapping_mul(0x100_0000_01b3);
                }
                h
            })
        });
    crate::core::text::text_base_key(texture, override_hash)
}

fn compose_source_texts(
    textures: &mut TextureStore,
    st: &mut RenderState,
    source: &LayerId,
    base: Texture,
    base_key: u64,
    texts: &[yu_gfx::TextDraw],
    texts_signature: u64,
) -> Result<Rc<Texture>, String> {
    let dims = (base.width, base.height);
    if dims.0 == 0 || dims.1 == 0 {
        return Err("text.layer_base: text.layer_size_unknown".to_string());
    }
    let draws: Vec<&yu_gfx::TextDraw> = texts.iter().collect();
    let images = text_images_for_draws(textures, &draws);
    let key = LayerId::new([source.as_bytes(), b"\0#t"].concat());
    let base = Rc::new(base);
    let (composed, _stats) = st.text.compose_layer_cached_assets(
        &key,
        texts_signature,
        base_key,
        dims,
        &draws,
        None,
        &images,
        || Ok(Rc::clone(&base)),
    )?;
    Ok(composed.map_or(base, |composed| composed.texture))
}

fn layer_surface(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    id: &LayerId,
    st: &mut RenderState,
    fallback: Option<&TextureRef>,
) -> Result<Surface, String> {
    let layer = frame.layers.iter().find(|layer| &layer.id == id);

    let replaced = matches!(
        (layer, fallback),
        (Some(layer), Some(fallback)) if layer.texture != *fallback
    );

    if !replaced || matches!(fallback, Some(TextureRef::Snapshot(_))) {
        if let Some(texture) = st
            .texture_overrides
            .get(id)
            .filter(|_| !st.text_override_ids.contains(id))
        {
            let provenance_ok = match fallback {
                Some(fallback) => st
                    .override_bases
                    .get(id)
                    .map_or(!replaced, |base| base == fallback),
                None => true,
            };
            if provenance_ok {
                return Ok(Surface::from_texture(texture));
            }
        }
    }
    let texture = match (layer, fallback) {
        (Some(layer), Some(fallback)) if layer.texture != *fallback => fallback,
        (Some(layer), _) => &layer.texture,
        (None, Some(fallback)) => fallback,
        (None, None) => return Err("gfx.copy.source.gone".to_string()),
    };
    match texture {
        TextureRef::Asset(key) => textures
            .resolve(key)
            .map(Surface::from_texture)
            .map_err(|diag| diag.code.to_string()),
        TextureRef::Movie { asset, frame } => textures
            .resolve_movie(asset, *frame)
            .map(Surface::from_texture)
            .map_err(|diag| diag.code.to_string()),
        TextureRef::SolidBlack1x1 => Ok(Surface::from_texture(&solid_fill_texture(
            layer.map(|l| l.as_ref()),
        ))),
        TextureRef::Snapshot(copy_id) => snapshots
            .get(copy_id)
            .map(|surface| (**surface).clone())
            .ok_or_else(|| "gfx.copy.source.snapshot_missing".to_string()),
        TextureRef::Offscreen(group) => compose_group(textures, snapshots, frame, group, st),
        TextureRef::None => Err("gfx.copy.source.texture_none".to_string()),
    }
}

fn base_texture(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    target: &LayerId,
    fallback: Option<&TextureRef>,
    recorded: Option<&ImageTargetBase>,
    solid_size: Option<(u32, u32)>,
) -> Result<Texture, String> {
    let layer = frame.layers.iter().find(|layer| &layer.id == target);

    let recorded_texture = if layer.is_none() {
        recorded.map(|base| &base.texture)
    } else {
        None
    };
    let live = layer
        .map(|layer| &layer.texture)
        .filter(|texture| !matches!(texture, TextureRef::None));
    let texture = if let Some(recorded_texture) = recorded_texture {
        recorded_texture
    } else {
        match (live, fallback) {
            (Some(live), Some(fallback)) if *live != *fallback => fallback,
            (Some(live), _) => live,
            (None, Some(fallback)) => fallback,
            (None, None) => {
                return Err(if layer.is_some() {
                    "gfx.imageop.texture.none"
                } else {
                    "gfx.imageop.target.unsupported"
                }
                .to_string())
            }
        }
    };
    let fill = if layer.is_some() {
        layer.and_then(|layer| layer.fill)
    } else {
        recorded.and_then(|base| base.fill)
    };
    let explicit_size = solid_size.or_else(|| {
        if layer.is_some() {
            layer
                .and_then(|layer| layer.image_size())
                .map(|size| (size.width, size.height))
        } else {
            recorded
                .and_then(|base| base.size)
                .map(|size| (size.width, size.height))
        }
    });
    match texture {
        TextureRef::Asset(key) => textures
            .resolve(key)
            .map(|texture| Texture {
                width: texture.width,
                height: texture.height,
                rgba: texture.rgba.clone(),
            })
            .map_err(|diag| diag.code.to_string()),
        TextureRef::Movie { asset, frame } => textures
            .resolve_movie(asset, *frame)
            .map(|texture| Texture {
                width: texture.width,
                height: texture.height,
                rgba: texture.rgba.clone(),
            })
            .map_err(|diag| diag.code.to_string()),
        TextureRef::SolidBlack1x1 => Ok(solid_fill_texture_with(fill, explicit_size)),
        TextureRef::Snapshot(copy_id) => snapshots
            .get(copy_id)
            .map(|surface| Texture {
                width: surface.width,
                height: surface.height,
                rgba: surface.rgba.clone(),
            })
            .ok_or_else(|| "gfx.imageop.copy_source.unsupported".to_string()),
        TextureRef::Offscreen(_) => Err("gfx.imageop.target.group".to_string()),
        TextureRef::None => Err("gfx.imageop.texture.none".to_string()),
    }
}

fn draw_op(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    op: &Op,
    dst: &mut Surface,
    st: &mut RenderState,
) {
    st.report.ops_total += 1;
    match op {
        Op::Layer(layer) => {
            apply_layer_text(textures, snapshots, frame, layer, st);
            draw_layer(textures, snapshots, frame, op, layer, dst, st)
        }
        Op::Group(group) => {
            if !group.layer.visible {
                st.skip_op(op, "invisible");
                return;
            }
            if let Some(why) = status_reason(op) {
                st.skip_op(op, why);
                return;
            }
            let Some(mode) = supported_blend(group.layer.blend) else {
                st.skip_op(op, format!("blend.{}", group.layer.blend.name()));
                return;
            };
            let Some(surface) = st.offscreens.get(&group.offscreen) else {
                st.skip_op(op, "offscreen.missing");
                return;
            };
            let (width, height) = (surface.width, surface.height);
            if width == 0 || height == 0 {
                st.skip_op(op, "group.size.zero");
                return;
            }
            let (x, y) = (group.layer.transform.x, group.layer.transform.y);
            let filter = frame.filter.mag;
            {
                let image = ImageRef::from_surface(surface);
                let (draw_w, draw_h) = scaled_dims(&group.layer, width, height);
                draw_image(
                    dst,
                    image,
                    x,
                    y,
                    draw_w,
                    draw_h,
                    group.layer.alpha,
                    mode,
                    filter,
                    None,
                    group.layer.alpha_aware,
                );
            }
            st.report.ops_drawn += 1;
        }
        Op::Transition(transition) => {
            draw_transition(textures, snapshots, frame, op, transition, dst, st)
        }
        Op::Mask(_) => {
            let reason = status_reason(op).unwrap_or("mask.unsupported");
            st.skip_op(op, reason);
        }
        Op::Copy(_) => {
            let reason = status_reason(op).unwrap_or("copy.unsupported");
            st.skip_op(op, reason);
        }
        Op::Image(_) => {
            let reason = status_reason(op).unwrap_or("imageop.unsupported");
            st.skip_op(op, reason);
        }
    }
}

fn apply_layer_text(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    layer: &Layer,
    st: &mut RenderState,
) {
    let draws: Vec<&TextDraw> = frame
        .text_draws
        .iter()
        .filter(|d| d.target == layer.id)
        .collect();
    let layout = frame
        .text_layout
        .as_ref()
        .filter(|l| l.target.as_ref() == Some(&layer.id));
    if draws.is_empty() && layout.is_none() {
        return;
    }
    if !layer.visible {
        return;
    }

    if !st.text_composed.insert(layer.id.clone()) {
        return;
    }

    let revision = frame.text_revisions.get(&layer.id).copied().unwrap_or(0);
    let override_hash = st
        .texture_overrides
        .get(&layer.id)
        .map(|t| texture_content_hash(t))
        .or_else(|| {
            layer.fill.map(|px| {
                let mut h = 0xcbf2_9ce4_8422_2325u64;
                for b in px {
                    h ^= u64::from(b);
                    h = h.wrapping_mul(0x100_0000_01b3);
                }
                h
            })
        });
    let base_key = text_base_key(&layer.texture, override_hash);
    let dims = match st.texture_overrides.get(&layer.id) {
        Some(t) => Ok((t.width, t.height)),
        None => layer_base_dims(textures, snapshots, layer),
    };
    let images = text_images_for_draws(textures, &draws);
    let composed = match dims {
        Ok(dims) => {
            let overrides = &st.texture_overrides;
            st.text.compose_layer_cached_assets(
                &layer.id,
                revision,
                base_key,
                dims,
                &draws,
                layout,
                &images,
                || match overrides.get(&layer.id) {
                    Some(t) => Ok(t.clone()),
                    None => layer_base(textures, snapshots, layer).map(Rc::new),
                },
            )
        }
        Err(reason) => Err(reason),
    };
    let composed = match composed {
        Ok((composed, stats)) => {
            merge_text_stats(&mut st.report, stats);
            composed
        }
        Err(reason) => {
            let why = format!("text.layer_base: {reason}");
            if !st.report.text_diags.contains(&why) {
                st.report.text_diags.push(why);
                st.report.text_diags.sort();
            }
            return;
        }
    };
    if let Some(composed) = composed {
        st.texture_overrides
            .insert(layer.id.clone(), composed.texture);
        st.text_override_ids.insert(layer.id.clone());
    }
}

fn text_images_for_draws(
    textures: &mut TextureStore,
    draws: &[&TextDraw],
) -> std::collections::BTreeMap<Vec<u8>, std::rc::Rc<Texture>> {
    let mut images = std::collections::BTreeMap::new();
    for draw in draws {
        let Some(image) = &draw.image else {
            continue;
        };
        if images.contains_key(&image.asset) {
            continue;
        }

        if let Ok(texture) = textures.resolve_shared(&image.asset) {
            images.insert(image.asset.clone(), texture);
        }
    }
    images
}

fn merge_text_stats(report: &mut RenderReport, stats: TextPaintStats) {
    report.text_draws += stats.draws;
    report.text_glyphs += stats.glyphs;
    report.text_missing += stats.missing;
    for d in stats.diags {
        if !report.text_diags.contains(&d) {
            report.text_diags.push(d);
            report.text_diags.sort();
        }
    }
}

fn draw_transition(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    op: &Op,
    transition: &yu_gfx::TransitionDraw,
    dst: &mut Surface,
    st: &mut RenderState,
) {
    let layer = &transition.layer;
    if !layer.visible {
        st.skip_op(op, "invisible");
        return;
    }
    if let Some(why) = status_reason(op) {
        st.skip_op(op, why);
        return;
    }
    let Some(mode) = supported_blend(layer.blend) else {
        st.skip_op(op, format!("blend.{}", layer.blend.name()));
        return;
    };

    let Some(to) = transition.to.as_ref() else {
        draw_layer(textures, snapshots, frame, op, layer, dst, st);
        return;
    };

    let layer_fill = |id: Option<&yu_gfx::LayerId>| {
        id.and_then(|id| frame.layers.iter().find(|l| &l.id == id))
            .and_then(|l| l.fill)
    };
    let from = match resolve_source_with_override(
        textures,
        snapshots,
        st,
        transition.from_layer.as_ref(),
        layer_fill(transition.from_layer.as_ref()),
        &transition.from,
    ) {
        Ok(image) => image,
        Err(reason) => {
            st.skip_op(op, reason);
            return;
        }
    };

    let mask_fill = layer_fill(transition.to_layer.as_ref());
    let mask = match transition.to_base.as_ref() {
        Some(base) => resolve_source_with_override(textures, snapshots, st, None, mask_fill, base),
        None => resolve_source_with_override(
            textures,
            snapshots,
            st,
            transition.to_layer.as_ref(),
            mask_fill,
            to,
        ),
    };
    let mask = match mask {
        Ok(image) => image,
        Err(reason) => {
            st.skip_op(op, reason);
            return;
        }
    };
    let from_ref = from.as_image();
    let mask_ref = mask.as_image();
    let (width, height) = match layer.image_size() {
        Some(size) => (size.width, size.height),
        None => (from_ref.width, from_ref.height),
    };
    let filter = pick_filter(frame, from_ref.width, from_ref.height, width, height);
    let (x, y) = (layer.transform.x, layer.transform.y);

    let (draw_w, draw_h) = scaled_dims(layer, width, height);
    draw_image(
        dst,
        from_ref,
        x,
        y,
        draw_w,
        draw_h,
        layer.alpha,
        mode,
        filter,
        Some(TransitionMask {
            image: mask_ref,
            t: transition.t,
            ta: transition.ta,
            layer_a: layer.alpha,
            transform: transition.mask_transform,
        }),
        layer.alpha_aware,
    );
    st.report.ops_drawn += 1;
}

struct OwnedImage {
    width: u32,
    height: u32,
    rgba: Vec<u8>,
}

impl OwnedImage {
    fn as_image(&self) -> ImageRef<'_> {
        ImageRef {
            width: self.width,
            height: self.height,
            rgba: &self.rgba,
        }
    }
}

fn resolve_source_with_override(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    st: &RenderState,
    layer: Option<&LayerId>,
    fill: Option<[u8; 4]>,
    texture: &TextureRef,
) -> Result<OwnedImage, String> {
    if let Some(id) = layer {
        if let Some(owned) = st.texture_overrides.get(id) {
            return Ok(OwnedImage {
                width: owned.width,
                height: owned.height,
                rgba: owned.rgba.clone(),
            });
        }
    }
    resolve_source(textures, snapshots, st, fill, texture)
}

fn resolve_source(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    st: &RenderState,
    fill: Option<[u8; 4]>,
    texture: &TextureRef,
) -> Result<OwnedImage, String> {
    match texture {
        TextureRef::Asset(key) => textures
            .resolve(key)
            .map(|texture| OwnedImage {
                width: texture.width,
                height: texture.height,
                rgba: texture.rgba.clone(),
            })
            .map_err(|diag| diag.code.to_string()),
        TextureRef::Movie { asset, frame } => textures
            .resolve_movie(asset, *frame)
            .map(|texture| OwnedImage {
                width: texture.width,
                height: texture.height,
                rgba: texture.rgba.clone(),
            })
            .map_err(|diag| diag.code.to_string()),

        TextureRef::SolidBlack1x1 => Ok(OwnedImage {
            width: 1,
            height: 1,
            rgba: fill.unwrap_or(SOLID_BLACK_PX).to_vec(),
        }),
        TextureRef::Snapshot(copy_id) => snapshots
            .get(copy_id)
            .map(|surface| OwnedImage {
                width: surface.width,
                height: surface.height,
                rgba: surface.rgba.clone(),
            })
            .ok_or_else(|| "snapshot.unsupported".to_string()),
        TextureRef::Offscreen(id) => st
            .offscreens
            .get(id)
            .map(|surface| OwnedImage {
                width: surface.width,
                height: surface.height,
                rgba: surface.rgba.clone(),
            })
            .ok_or_else(|| "offscreen.missing".to_string()),
        TextureRef::None => Err("texture.none".to_string()),
    }
}

fn draw_layer(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    op: &Op,
    layer: &Layer,
    dst: &mut Surface,
    st: &mut RenderState,
) {
    if !layer.visible {
        st.skip_op(op, "invisible");
        return;
    }
    if let Some(why) = status_reason(op) {
        st.skip_op(op, why);
        return;
    }
    if !layer.parts.is_empty() {
        st.skip_op(op, "gfx.parts.unsupported");
        return;
    }
    let Some(mode) = supported_blend(layer.blend) else {
        st.skip_op(op, format!("blend.{}", layer.blend.name()));
        return;
    };
    let (scale_x, scale_y) = layer.affine_scale();

    let pixel_alpha = layer.alpha_aware
        || match &layer.texture {
            TextureRef::Asset(key) => textures.has_alpha_channel(key),
            _ => false,
        };

    let override_ok = st
        .override_bases
        .get(&layer.id)
        .is_none_or(|base| base == &layer.texture);
    if let Some(texture) = st.texture_overrides.get(&layer.id).filter(|_| override_ok) {
        let (width, height) = match layer.image_size() {
            Some(size) => (size.width, size.height),
            None => (texture.width, texture.height),
        };
        let filter = pick_filter(frame, texture.width, texture.height, width, height);
        let (x, y) = (layer.transform.x, layer.transform.y);
        {
            let image = ImageRef::from_texture(texture);
            let (draw_w, draw_h) = scaled_dims(layer, width, height);
            draw_image(
                dst,
                image,
                x,
                y,
                draw_w,
                draw_h,
                layer.alpha,
                mode,
                filter,
                None,
                pixel_alpha,
            );
        }
        st.report.ops_drawn += 1;
        return;
    }
    let (explicit_width, explicit_height) = match layer.image_size() {
        Some(size) => (Some(size.width), Some(size.height)),
        None => (None, None),
    };

    match &layer.texture {
        TextureRef::Movie {
            asset,
            frame: movie_frame,
        } => match textures.resolve_movie(asset, *movie_frame) {
            Ok(texture) => {
                let (src_w, src_h) = (texture.width, texture.height);
                let (width, height) = match layer.image_size() {
                    Some(size) => (size.width, size.height),
                    None => (src_w, src_h),
                };
                let filter = pick_filter(frame, src_w, src_h, width, height);
                let (x, y) = (layer.transform.x, layer.transform.y);
                {
                    let image = ImageRef::from_texture(texture);
                    draw_image(
                        dst,
                        image,
                        x,
                        y,
                        f64::from(width) * scale_x,
                        f64::from(height) * scale_y,
                        layer.alpha,
                        mode,
                        filter,
                        None,
                        pixel_alpha,
                    );
                }
                st.report.ops_drawn += 1;
            }
            Err(diag) => st.skip_op(op, diag.code.to_string()),
        },
        TextureRef::Asset(key) => match textures.resolve(key) {
            Ok(texture) => {
                let (natural_width, natural_height) = (texture.width, texture.height);

                let (width, height) = match layer.image_size() {
                    Some(size) => (size.width, size.height),
                    None => (natural_width, natural_height),
                };
                let filter = pick_filter(frame, natural_width, natural_height, width, height);
                let (x, y) = (layer.transform.x, layer.transform.y);
                {
                    let image = ImageRef::from_texture(texture);
                    draw_image(
                        dst,
                        image,
                        x,
                        y,
                        f64::from(width) * scale_x,
                        f64::from(height) * scale_y,
                        layer.alpha,
                        mode,
                        filter,
                        None,
                        pixel_alpha,
                    );
                }
                st.report.ops_drawn += 1;
            }
            Err(diag) => st.skip_op(op, diag.code.to_string()),
        },
        TextureRef::SolidBlack1x1 => {
            let width = explicit_width.unwrap_or(1);
            let height = explicit_height.unwrap_or(1);
            let filter = pick_filter(frame, 1, 1, width, height);
            let (x, y) = (layer.transform.x, layer.transform.y);
            let px = layer.fill.unwrap_or(SOLID_BLACK_PX);
            {
                let image = ImageRef {
                    width: 1,
                    height: 1,
                    rgba: &px,
                };
                draw_image(
                    dst,
                    image,
                    x,
                    y,
                    f64::from(width) * scale_x,
                    f64::from(height) * scale_y,
                    layer.alpha,
                    mode,
                    filter,
                    None,
                    pixel_alpha,
                );
            }
            st.report.ops_drawn += 1;
        }
        TextureRef::Offscreen(id) => {
            let Some(surface) = st.offscreens.get(id) else {
                st.skip_op(op, "offscreen.missing");
                return;
            };
            let (width, height) = (surface.width, surface.height);
            let (x, y) = (layer.transform.x, layer.transform.y);
            {
                let image = ImageRef::from_surface(surface);
                draw_image(
                    dst,
                    image,
                    x,
                    y,
                    f64::from(width) * scale_x,
                    f64::from(height) * scale_y,
                    layer.alpha,
                    mode,
                    frame.filter.mag,
                    None,
                    pixel_alpha,
                );
            }
            st.report.ops_drawn += 1;
        }
        TextureRef::Snapshot(copy_id) => {
            let Some(surface) = snapshots.get(copy_id) else {
                st.skip_op(op, "snapshot.unsupported");
                return;
            };
            let (width, height) = match layer.image_size() {
                Some(size) => (size.width, size.height),
                None => (surface.width, surface.height),
            };
            let filter = pick_filter(frame, surface.width, surface.height, width, height);
            let (x, y) = (layer.transform.x, layer.transform.y);
            {
                let image = ImageRef::from_surface(surface);
                draw_image(
                    dst,
                    image,
                    x,
                    y,
                    f64::from(width) * scale_x,
                    f64::from(height) * scale_y,
                    layer.alpha,
                    mode,
                    filter,
                    None,
                    pixel_alpha,
                );
            }
            st.report.ops_drawn += 1;
        }
        TextureRef::None => st.skip_op(op, "texture.none"),
    }
}

struct RenderState<'a> {
    offscreens: BTreeMap<LayerId, Surface>,

    diffusion_seed: &'a mut u32,

    texture_overrides: BTreeMap<LayerId, Rc<Texture>>,

    override_bases: BTreeMap<LayerId, TextureRef>,

    text_override_ids: BTreeSet<LayerId>,

    text_composed: BTreeSet<LayerId>,
    skipped: BTreeMap<(&'static str, String, String), u32>,

    failed_targets: BTreeSet<Vec<u8>>,
    report: RenderReport,

    text: &'a mut TextComposer,
}

impl<'a> RenderState<'a> {
    fn new(
        frame: &CompositorFrame,
        text: &'a mut TextComposer,
        diffusion_seed: &'a mut u32,
    ) -> Self {
        let visible_layers = frame.layers.iter().filter(|l| l.visible).count();
        Self {
            offscreens: BTreeMap::new(),
            diffusion_seed,
            texture_overrides: BTreeMap::new(),
            override_bases: BTreeMap::new(),
            text_override_ids: BTreeSet::new(),
            text_composed: BTreeSet::new(),
            skipped: BTreeMap::new(),
            failed_targets: BTreeSet::new(),
            text,
            report: RenderReport {
                frame: frame.frame,
                viewport_width: frame.viewport.width,
                viewport_height: frame.viewport.height,
                layers: frame.layers.len(),

                active_layers: frame.layers.len(),
                visible_layers,
                passes: 0,
                offscreen_passes: 0,
                ops_total: 0,
                ops_drawn: 0,
                skipped_ops_total: 0,
                skipped: Vec::new(),
                failed_targets: Vec::new(),
                missing_assets: Vec::new(),
                skipped_text: frame.text.iter().filter(|t| t.flags.is_none()).count(),
                text_draws: 0,
                text_glyphs: 0,
                text_missing: 0,
                text_diags: Vec::new(),
                filter_mag: frame.filter.mag.as_str(),
                filter_min: frame.filter.min.as_str(),
                filter_mip: frame.filter.mip.as_str(),
                filter_source: frame.filter.source.as_str(),
                color_space: frame.color_space.as_str(),
            },
        }
    }

    fn skip_op(&mut self, op: &Op, reason: impl Into<String>) {
        self.report.skipped_ops_total += 1;
        if let Some(target) = texture_target_bytes(op) {
            self.failed_targets.insert(target.to_vec());
        }
        let key = (op_kind(op), reason.into(), op_target(op));
        *self.skipped.entry(key).or_insert(0) += 1;
    }

    fn finish(mut self) -> RenderReport {
        self.report.skipped = self
            .skipped
            .into_iter()
            .map(|((kind, reason, target), count)| SkippedOp {
                kind,
                reason,
                target,
                count,
            })
            .collect();
        self.report.failed_targets = self.failed_targets.into_iter().collect();
        self.report
    }
}

fn op_predict_drawable(op: &Op, offscreens: &BTreeMap<&LayerId, bool>) -> bool {
    if !matches!(op.status(), OpStatus::Executable) {
        return false;
    }
    match op {
        Op::Layer(layer) => layer_predict_drawable(layer, offscreens),
        Op::Group(group) => {
            group.layer.visible
                && group.layer.parts.is_empty()
                && supported_blend(group.layer.blend).is_some()
                && offscreens.get(&group.offscreen).copied().unwrap_or(false)
        }

        Op::Transition(transition) => {
            transition.layer.visible
                && transition.layer.parts.is_empty()
                && supported_blend(transition.layer.blend).is_some()
                && matches!(
                    transition.from,
                    TextureRef::Asset(_) | TextureRef::SolidBlack1x1 | TextureRef::Movie { .. }
                )
        }

        Op::Mask(_) | Op::Copy(_) | Op::Image(_) => false,
    }
}

fn layer_predict_drawable(layer: &Layer, offscreens: &BTreeMap<&LayerId, bool>) -> bool {
    if !layer.visible || !layer.parts.is_empty() || supported_blend(layer.blend).is_none() {
        return false;
    }
    match &layer.texture {
        TextureRef::Asset(_) | TextureRef::Movie { .. } => true,
        TextureRef::SolidBlack1x1 => true,
        TextureRef::Offscreen(id) => offscreens.get(id).copied().unwrap_or(false),
        TextureRef::Snapshot(_) | TextureRef::None => false,
    }
}

fn group_surface_size(frame: &CompositorFrame, id: &LayerId) -> (u32, u32) {
    frame
        .layers
        .iter()
        .find(|layer| &layer.id == id)
        .and_then(|layer| layer.group_size())
        .map_or((0, 0), |size| (size.width, size.height))
}

fn status_reason(op: &Op) -> Option<&'static str> {
    match op.status() {
        OpStatus::Executable => None,
        OpStatus::Unimplemented(why) => Some(why),
    }
}

fn supported_blend(mode: BlendMode) -> Option<BlendMode> {
    Some(mode.engine_effective())
}

fn pick_filter(
    frame: &CompositorFrame,
    source_width: u32,
    source_height: u32,
    dest_width: u32,
    dest_height: u32,
) -> FilterMode {
    if dest_width > source_width || dest_height > source_height {
        frame.filter.mag
    } else {
        frame.filter.min
    }
}

fn op_kind(op: &Op) -> &'static str {
    match op {
        Op::Layer(_) => "layer",
        Op::Group(_) => "group",
        Op::Transition(_) => "transition",
        Op::Mask(_) => "mask",
        Op::Copy(_) => "copy",
        Op::Image(_) => "image",
    }
}

fn op_target(op: &Op) -> String {
    match op {
        Op::Layer(layer) => layer.id.display(),
        Op::Group(group) => group.layer.id.display(),
        Op::Transition(transition) => transition.layer.id.display(),
        Op::Mask(mask) => mask.layer.id.display(),
        Op::Copy(copy) => copy.dest.display(),
        Op::Image(image) => image.target.as_ref().unwrap_or(&image.source).display(),
    }
}

fn texture_target_bytes(op: &Op) -> Option<&[u8]> {
    match op {
        Op::Copy(copy) => Some(copy.dest.as_bytes()),
        Op::Image(image) => Some(image.target.as_ref().unwrap_or(&image.source).as_bytes()),
        _ => None,
    }
}

#[derive(Clone, Copy)]
struct ImageRef<'a> {
    width: u32,
    height: u32,
    rgba: &'a [u8],
}

impl<'a> ImageRef<'a> {
    fn from_texture(texture: &'a Texture) -> Self {
        Self {
            width: texture.width,
            height: texture.height,
            rgba: &texture.rgba,
        }
    }

    fn from_surface(surface: &'a Surface) -> Self {
        Self {
            width: surface.width,
            height: surface.height,
            rgba: &surface.rgba,
        }
    }

    fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y as usize) * (self.width as usize) + x as usize) * 4;
        [
            self.rgba[i],
            self.rgba[i + 1],
            self.rgba[i + 2],
            self.rgba[i + 3],
        ]
    }
}

#[derive(Clone, Copy)]
struct TransitionMask<'a> {
    image: ImageRef<'a>,

    t: i16,

    ta: i16,

    layer_a: i16,

    transform: yu_gfx::MaskTransform,
}

fn scaled_dims(layer: &Layer, width: u32, height: u32) -> (f64, f64) {
    let (sx, sy) = layer.affine_scale();
    (f64::from(width) * sx, f64::from(height) * sy)
}

#[allow(clippy::too_many_arguments)]
fn draw_image(
    dst: &mut Surface,
    image: ImageRef<'_>,
    x: f64,
    y: f64,
    dest_width: f64,
    dest_height: f64,
    layer_a: i16,
    blend: BlendMode,
    filter: FilterMode,
    transition: Option<TransitionMask<'_>>,
    pixel_alpha: bool,
) {
    if layer_a == 0 {
        return;
    }

    if transition.as_ref().is_some_and(|mask| mask.t <= 0) {
        return;
    }
    let transition = transition.filter(|mask| mask.t < 256);

    let alpha = if transition.is_some() {
        ((f64::from(layer_a.clamp(0, 256)) * 255.0) / 256.0).round() as u8
    } else {
        layer_alpha(layer_a)
    };
    if dest_width == 0.0
        || dest_height == 0.0
        || image.width == 0
        || image.height == 0
        || dst.width == 0
        || dst.height == 0
    {
        return;
    }

    let flip_x = dest_width < 0.0;
    let flip_y = dest_height < 0.0;
    let (left, top) = if flip_x { (x + dest_width, y) } else { (x, y) };
    let (left, top) = if flip_y {
        (left, top + dest_height)
    } else {
        (left, top)
    };
    let width = dest_width.abs();
    let height = dest_height.abs();

    let clip_x0 = (left.floor() as i64).max(0);
    let clip_y0 = (top.floor() as i64).max(0);
    let clip_x1 = ((left + width).ceil() as i64).min(i64::from(dst.width));
    let clip_y1 = ((top + height).ceil() as i64).min(i64::from(dst.height));
    if clip_x1 <= clip_x0 || clip_y1 <= clip_y0 {
        return;
    }
    let integral =
        left.fract() == 0.0 && top.fract() == 0.0 && width.fract() == 0.0 && height.fract() == 0.0;
    let dest_w_u = width as u32;
    let dest_h_u = height as u32;
    let direct = integral && dest_w_u == image.width && dest_h_u == image.height;
    if direct && transition.is_none() && blend == BlendMode::Normal {
        draw_direct_normal(
            dst,
            image,
            left as i64,
            top as i64,
            flip_x,
            flip_y,
            layer_a,
            pixel_alpha,
            (clip_x0, clip_y0, clip_x1, clip_y1),
        );
        return;
    }

    let shader_stage = transition.is_some();

    let mut mm3 = [0; 4];
    for py in clip_y0..clip_y1 {
        let mut kernel = RowKernel::new(
            blend,
            layer_a,
            pixel_alpha,
            ((py * i64::from(dst.width) + clip_x0) * 4) as usize,
            (clip_x1 - clip_x0) as usize,
        )
        .with_mm3(mm3);
        for px in clip_x0..clip_x1 {
            let dxf = if flip_x {
                x - (px as f64 + 0.5)
            } else {
                (px as f64 + 0.5) - x
            };
            let dyf = if flip_y {
                y - (py as f64 + 0.5)
            } else {
                (py as f64 + 0.5) - y
            };
            let src = if direct {
                let sx = (dxf.max(0.0) as u32).min(image.width - 1);
                let sy = (dyf.max(0.0) as u32).min(image.height - 1);
                image.pixel(sx, sy)
            } else if integral {
                sample(
                    image,
                    dxf.max(0.0) as u32,
                    dyf.max(0.0) as u32,
                    dest_w_u,
                    dest_h_u,
                    filter,
                )
            } else {
                sample_subpixel(image, dxf, dyf, dest_width, dest_height, filter)
            };
            let mut mask_pixel = [0u8; 4];
            let alpha = match transition {
                Some(mask) => {
                    let mask_dxf = if mask.transform.flip_h {
                        dest_width - dxf
                    } else {
                        dxf
                    };
                    let mask_dyf = if mask.transform.flip_v {
                        dest_height - dyf
                    } else {
                        dyf
                    };
                    let mut mask_px = if integral
                        && dest_w_u == mask.image.width
                        && dest_h_u == mask.image.height
                    {
                        let mx = (mask_dxf.max(0.0) as u32).min(mask.image.width - 1);
                        let my = (mask_dyf.max(0.0) as u32).min(mask.image.height - 1);
                        mask.image.pixel(mx, my)
                    } else if integral {
                        sample(
                            mask.image,
                            mask_dxf.max(0.0) as u32,
                            mask_dyf.max(0.0) as u32,
                            dest_w_u,
                            dest_h_u,
                            filter,
                        )
                    } else {
                        sample_subpixel(
                            mask.image,
                            mask_dxf,
                            mask_dyf,
                            dest_width,
                            dest_height,
                            filter,
                        )
                    };
                    if mask.transform.reverse {
                        for c in 0..3 {
                            mask_px[c] = 255 - mask_px[c];
                        }
                    }
                    mask_pixel = mask_px;

                    yu_gfx::mask_transition_alpha(mask_px[2], mask.t, mask.ta, mask.layer_a)
                }
                None => alpha,
            };
            let src_alpha = mul255(src[3], alpha);
            let dst_x = px as u32;
            let dst_y = py as u32;
            let dst_px = dst
                .pixel(dst_x, dst_y)
                .expect("clipped destination is inside surface");
            let out = if let Some(mask) = &transition {
                let per_channel =
                    !pixel_alpha && mask.layer_a >= 256 && mask.ta > 0 && mask.ta < 256;
                let exact = if blend.engine_effective() == BlendMode::Normal {
                    yu_gfx::mask_transition_normal(
                        dst_px,
                        src,
                        mask_pixel,
                        mask.t,
                        mask.ta,
                        mask.layer_a,
                        pixel_alpha,
                    )
                } else {
                    None
                };
                if let Some(out) = exact {
                    out
                } else {
                    let mut out = dst_px;
                    for c in 0..3 {
                        let engine_byte = if per_channel { c } else { 2 };
                        let coverage = mul255(
                            src[3],
                            yu_gfx::mask_transition_alpha(
                                mask_pixel[engine_byte],
                                mask.t,
                                mask.ta,
                                mask.layer_a,
                            ),
                        );
                        out[c] = yu_gfx::surface::composite::blend_channel_shader(
                            dst_px[c], src[c], coverage, blend,
                        );
                    }
                    out
                }
            } else if shader_stage {
                blend_pixel_shader(dst_px, src, src_alpha, blend)
            } else {
                kernel.blend(dst_px, src)
            };
            dst.set_pixel(dst_x, dst_y, out);
        }
        mm3 = kernel.mm3();
    }
}

#[allow(clippy::too_many_arguments)]
fn draw_direct_normal(
    dst: &mut Surface,
    image: ImageRef<'_>,
    left: i64,
    top: i64,
    flip_x: bool,
    flip_y: bool,
    layer_a: i16,
    pixel_alpha: bool,
    clip: (i64, i64, i64, i64),
) {
    let (clip_x0, clip_y0, clip_x1, clip_y1) = clip;
    let src_stride = image.width as usize;
    let dst_stride = dst.width as usize;
    let mut mm3 = [0; 4];
    for py in clip_y0..clip_y1 {
        let sy = if flip_y {
            image.height as i64 - 1 - (py - top)
        } else {
            py - top
        };
        let mut kernel = RowKernel::new(
            BlendMode::Normal,
            layer_a,
            pixel_alpha,
            ((py * i64::from(dst.width) + clip_x0) * 4) as usize,
            (clip_x1 - clip_x0) as usize,
        )
        .with_mm3(mm3);
        if flip_x {
            for px in clip_x0..clip_x1 {
                let sx = image.width as i64 - 1 - (px - left);
                let src_index = ((sy as usize * src_stride) + sx as usize) * 4;
                let dst_index = ((py as usize * dst_stride) + px as usize) * 4;
                let src = image.rgba[src_index..src_index + 4].try_into().unwrap();
                let out = kernel.blend(dst.rgba[dst_index..dst_index + 4].try_into().unwrap(), src);
                dst.rgba[dst_index..dst_index + 4].copy_from_slice(&out);
            }
        } else {
            let src_index = ((sy as usize * src_stride) + (clip_x0 - left) as usize) * 4;
            let src = &image.rgba[src_index..src_index + (clip_x1 - clip_x0) as usize * 4];
            let dst_index = ((py as usize * dst_stride) + clip_x0 as usize) * 4;
            kernel.blend_row(&mut dst.rgba[dst_index..dst_index + src.len()], src);
        }
        mm3 = kernel.mm3();
    }
}

fn sample(
    image: ImageRef<'_>,
    dx: u32,
    dy: u32,
    dest_width: u32,
    dest_height: u32,
    filter: FilterMode,
) -> [u8; 4] {
    match filter {
        FilterMode::Point => {
            let sx = (i64::from(dx) * 2 + 1).saturating_mul(i64::from(image.width))
                / (i64::from(dest_width) * 2);
            let sy = (i64::from(dy) * 2 + 1).saturating_mul(i64::from(image.height))
                / (i64::from(dest_height) * 2);
            image.pixel(
                (sx as u32).min(image.width - 1),
                (sy as u32).min(image.height - 1),
            )
        }
        FilterMode::Linear | FilterMode::Anisotropic => {
            let (x0, fx) = axis_sample(dx, dest_width, image.width);
            let (y0, fy) = axis_sample(dy, dest_height, image.height);
            let x1 = (x0 + 1).min(image.width - 1);
            let y1 = (y0 + 1).min(image.height - 1);
            let c00 = image.pixel(x0, y0);
            let c10 = image.pixel(x1, y0);
            let c01 = image.pixel(x0, y1);
            let c11 = image.pixel(x1, y1);
            let fx = u64::from(fx);
            let fy = u64::from(fy);
            let w00 = (65536 - fx) * (65536 - fy);
            let w10 = fx * (65536 - fy);
            let w01 = (65536 - fx) * fy;
            let w11 = fx * fy;
            let mix = |a: u8, b: u8, c: u8, d: u8| -> u8 {
                let sum = u64::from(a) * w00
                    + u64::from(b) * w10
                    + u64::from(c) * w01
                    + u64::from(d) * w11
                    + (1 << 31);
                (sum >> 32).min(255) as u8
            };
            [
                mix(c00[0], c10[0], c01[0], c11[0]),
                mix(c00[1], c10[1], c01[1], c11[1]),
                mix(c00[2], c10[2], c01[2], c11[2]),
                mix(c00[3], c10[3], c01[3], c11[3]),
            ]
        }
    }
}

fn sample_subpixel(
    image: ImageRef<'_>,
    dxf: f64,
    dyf: f64,
    dest_width: f64,
    dest_height: f64,
    filter: FilterMode,
) -> [u8; 4] {
    if image.width == 0 || image.height == 0 || dest_width <= 0.0 || dest_height <= 0.0 {
        return [0, 0, 0, 0];
    }
    let sx = dxf * f64::from(image.width) / dest_width - 0.5;
    let sy = dyf * f64::from(image.height) / dest_height - 0.5;
    let max_x = (image.width - 1) as f64;
    let max_y = (image.height - 1) as f64;
    match filter {
        FilterMode::Point => {
            let x = sx.round().clamp(0.0, max_x) as u32;
            let y = sy.round().clamp(0.0, max_y) as u32;
            image.pixel(x, y)
        }
        FilterMode::Linear | FilterMode::Anisotropic => {
            let xf = sx.clamp(0.0, max_x);
            let yf = sy.clamp(0.0, max_y);
            let x0f = xf.floor();
            let y0f = yf.floor();
            let fx = xf - x0f;
            let fy = yf - y0f;
            let x0 = x0f as u32;
            let y0 = y0f as u32;
            let x1 = (x0 + 1).min(image.width - 1);
            let y1 = (y0 + 1).min(image.height - 1);
            let c00 = image.pixel(x0, y0);
            let c10 = image.pixel(x1, y0);
            let c01 = image.pixel(x0, y1);
            let c11 = image.pixel(x1, y1);
            let w00 = (1.0 - fx) * (1.0 - fy);
            let w10 = fx * (1.0 - fy);
            let w01 = (1.0 - fx) * fy;
            let w11 = fx * fy;
            let mut out = [0u8; 4];
            for c in 0..4 {
                let v = f64::from(c00[c]) * w00
                    + f64::from(c10[c]) * w10
                    + f64::from(c01[c]) * w01
                    + f64::from(c11[c]) * w11;
                out[c] = v.round().clamp(0.0, 255.0) as u8;
            }
            out
        }
    }
}

fn axis_sample(d: u32, dest_len: u32, source_len: u32) -> (u32, u32) {
    let t16 = (i64::from(d) * 2 + 1)
        .saturating_mul(i64::from(source_len))
        .saturating_mul(32768)
        / i64::from(dest_len)
        - 32768;
    let t16 = t16.max(0);
    let index = (t16 >> 16) as u32;
    if index >= source_len {
        (source_len - 1, 0)
    } else {
        (index, (t16 & 0xffff) as u32)
    }
}

#[cfg(test)]
fn stage_reduce(src: [u8; 4], _layer: f64, a: f64, mode: BlendMode) -> (f64, f64, f64) {
    let tex = |i: usize| f64::from(src[i]) / 255.0;

    match mode.engine_effective() {
        BlendMode::Normal | BlendMode::Add => (tex(0), tex(1), tex(2)),
        BlendMode::Multiply | BlendMode::Darken => (
            tex(0) * a + (1.0 - a),
            tex(1) * a + (1.0 - a),
            tex(2) * a + (1.0 - a),
        ),
        _ => (tex(0) * a, tex(1) * a, tex(2) * a),
    }
}

pub fn frame_has_drawable_output(frame: &CompositorFrame) -> bool {
    if frame.text_layout.is_some() || !frame.text_draws.is_empty() {
        return true;
    }
    let mut offscreen_drawable: BTreeMap<&LayerId, bool> = BTreeMap::new();
    for pass in &frame.passes {
        match &pass.target {
            PassTarget::Offscreen(id) => {
                let drawable = pass
                    .ops
                    .iter()
                    .any(|op| op_predict_drawable(op, &offscreen_drawable));
                offscreen_drawable.insert(id, drawable);
            }
            PassTarget::Screen => {
                if pass
                    .ops
                    .iter()
                    .any(|op| op_predict_drawable(op, &offscreen_drawable))
                {
                    return true;
                }
            }
            PassTarget::Texture(_) => {}
        }
    }
    false
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;
    use yu_gfx::surface::composite::blend_pixel;

    #[test]
    fn blend_normal_uses_source_alpha_squared_for_alpha_channel() {
        let out = blend_pixel(
            [0, 0, 0, 255],
            [255, 255, 255, 255],
            128,
            128,
            BlendMode::Normal,
        );
        assert_eq!(out, [128, 128, 128, 191]);
        let over_transparent = blend_pixel(
            [0, 0, 0, 0],
            [255, 255, 255, 255],
            128,
            128,
            BlendMode::Normal,
        );
        assert_eq!(over_transparent, [128, 128, 128, 64]);
    }

    #[test]
    fn direct_normal_matches_row_kernel() {
        for value in [0, 1, 127, 128, 254, 255] {
            for layer_a in [0i16, 1, 127, 128, 254, 255, 256] {
                for pixel_alpha in [false, true] {
                    let src = [value, 255 - value, value / 2, value];
                    let dst = [255 - value, value, 200, 255 - value];
                    let mut surface = Surface::new(1, 1, dst);
                    draw_direct_normal(
                        &mut surface,
                        ImageRef {
                            width: 1,
                            height: 1,
                            rgba: &src,
                        },
                        0,
                        0,
                        false,
                        false,
                        layer_a,
                        pixel_alpha,
                        (0, 0, 1, 1),
                    );
                    let mut kernel = RowKernel::new(BlendMode::Normal, layer_a, pixel_alpha, 0, 1);
                    assert_eq!(surface.rgba, kernel.blend(dst, src), "A={layer_a}");
                }
            }
        }
    }

    #[test]
    fn blend_add_and_subtract() {
        assert_eq!(
            blend_pixel(
                [10, 20, 30, 255],
                [100, 100, 100, 255],
                128,
                128,
                BlendMode::Add
            ),
            [60, 70, 80, 255]
        );
        assert_eq!(
            blend_pixel(
                [100, 100, 100, 255],
                [200, 200, 200, 255],
                128,
                128,
                BlendMode::Subtract
            ),
            [61, 61, 61, 127]
        );
    }

    #[test]
    fn blend_multiply_screen_lighten_darken_exclusion_opaque() {
        let dst = [100, 150, 200, 255];
        let src = [200, 100, 50, 255];
        assert_eq!(
            blend_pixel(dst, src, 255, 255, BlendMode::Multiply),
            [78, 59, 39, 255]
        );
        assert_eq!(
            blend_pixel(dst, src, 255, 255, BlendMode::Screen),
            [222, 191, 211, 255]
        );
        assert_eq!(
            blend_pixel(dst, src, 255, 255, BlendMode::Lighten),
            [200, 150, 200, 255]
        );
        assert_eq!(
            blend_pixel(dst, src, 255, 255, BlendMode::Darken),
            [100, 100, 50, 255]
        );
        assert_eq!(
            blend_pixel(dst, src, 255, 255, BlendMode::Exclusion),
            [143, 132, 172, 0]
        );
    }

    /// `reverse/evidence/cpu_blend_grid_game.tsv`: every mode × grey level × layer alpha (0, 1, 64,
    /// 127, 128, 129, 192, 255, 256) × pixel alpha × flag7e on a 2x2 group on the game build's
    /// compositor, all four output pixels, through the renderer's own per-pixel entry (`draw_image`
    /// on 2x2 surfaces; every pixel takes the MMX path there). Pixel (0,0) is the job's first MMX
    /// pixel: the real kernel reads the previous kernel call's `mm3` there
    /// (`cpu_blend_mm3_game.json`, recorded per cell), which the renderer cannot seed — it starts
    /// every job clean (RE-EUPHORIA.md §8.2.3) — so for a cell with a non-zero entry state the
    /// evidence pixel is checked against the kernel model seeded with it instead.
    #[test]
    fn draw_image_matches_game_build_compositor_grid() {
        use crate::test_evidence::{get, ints, rows};
        let text = include_str!("../../../../../reverse/evidence/cpu_blend_grid_game.tsv");
        let mm3 = rows(include_str!(
            "../../../../../reverse/evidence/cpu_blend_mm3_game.flat.tsv"
        ));
        let entries = ints(get(&mm3, "grid"));
        let mut checked = 0;
        let mut seeded = 0;
        let mut enters_kernel = 0;
        for (line, entry) in text
            .lines()
            .skip(1)
            .filter(|line| !line.is_empty())
            .zip(entries.chunks(7))
        {
            let row: Vec<i32> = line.split('\t').map(|v| v.parse().unwrap()).collect();
            assert_eq!(row.len(), 22, "ten cell columns + three more output pixels");
            let [m, dst, src, a, sa, flag7e] = <[i32; 6]>::try_from(row[..6].to_vec()).unwrap();
            assert_eq!(
                entry[..6],
                [
                    i64::from(m),
                    i64::from(dst),
                    i64::from(src),
                    i64::from(a),
                    i64::from(sa),
                    i64::from(flag7e)
                ],
                "mm3 entries follow the grid order"
            );
            let mode = BlendMode::from_code(i64::from(m)).unwrap();
            let pixel_alpha = flag7e == 1;
            assert_eq!(
                entry[6] >= 0,
                m == 0 && pixel_alpha && a >= 256,
                "only those cells enter 0x4020f8"
            );
            enters_kernel += usize::from(entry[6] > 0);
            let mut surface = Surface::new(2, 2, [dst as u8, dst as u8, dst as u8, 255]);
            let source = vec![src as u8, src as u8, src as u8, sa as u8].repeat(4);
            draw_image(
                &mut surface,
                ImageRef {
                    width: 2,
                    height: 2,
                    rgba: &source,
                },
                0.0,
                0.0,
                2.0,
                2.0,
                a as i16,
                mode,
                FilterMode::Point,
                None,
                pixel_alpha,
            );
            let recorded = |from: usize| -> [u8; 4] {
                [
                    row[from] as u8,
                    row[from + 1] as u8,
                    row[from + 2] as u8,
                    row[from + 3] as u8,
                ]
            };
            // The row calls thread mm3 from a clean start, so pixels 1..3 are exact.
            for (x, y, from) in [(1, 0, 10), (0, 1, 14), (1, 1, 18)] {
                assert_eq!(
                    surface.pixel(x, y).unwrap(),
                    recorded(from),
                    "grid {line} at ({x},{y})"
                );
            }
            let first = surface.pixel(0, 0).unwrap();
            if entry[6] > 0 {
                let v = entry[6] as u32;
                let mut carry = [
                    v & 0xff,
                    (v >> 8) & 0xff,
                    (v >> 16) & 0xff,
                    (v >> 24) & 0xff,
                ];
                let model = yu_gfx::surface::kernels::blend(
                    [dst as u8, dst as u8, dst as u8, 255],
                    [src as u8, src as u8, src as u8, sa as u8],
                    mode,
                    a,
                    pixel_alpha,
                    yu_gfx::surface::kernels::KernelPath::Mmx,
                    &mut carry,
                    yu_gfx::surface::kernels::KernelBuild::Game,
                );
                assert_eq!(model, recorded(6), "seeded first pixel {line}");
                seeded += 1;
            } else {
                assert_eq!(first, recorded(6), "grid {line} at (0,0)");
            }
            checked += 1;
        }
        assert_eq!(checked, 23040);
        assert_eq!(seeded, enters_kernel);
    }

    /// `reverse/evidence/render_compositor_vectors_game_diff.json` recomputed from the two flat
    /// files: every case it calls identical has identical leaves, every differing leaf is a
    /// 4-channel pixel (the 2014 runtime's per-pixel Normal and full Screen kernels; all
    /// structural results — orders, events, jobs, clipping, loader rules, masked jobs — agree).
    #[test]
    fn game_build_compositor_vectors_diff_report_matches_the_evidence() {
        use crate::test_evidence::{get, int, rows};
        let sdk = rows(include_str!(
            "../../../../../reverse/evidence/render_compositor_vectors.flat.tsv"
        ));
        let game = rows(include_str!(
            "../../../../../reverse/evidence/render_compositor_vectors_game.flat.tsv"
        ));
        let report = rows(include_str!(
            "../../../../../reverse/evidence/render_compositor_vectors_game_diff.flat.tsv"
        ));
        assert_eq!(sdk.len(), game.len(), "same leaves in both runs");
        for case in [
            "r1_z_order_and_reinsert",
            "r1_visibility_and_occluder",
            "r1_r2_nested_group_and_flag7e",
            "r2_coords_clipping_and_subdirty",
            "r2_normal_file_sx_sy",
            "r2_cpu_blend_modes",
            "r2_mask_transition_tid_ta",
            "r7_odd_and_1d_surfaces",
            "r2_mask_kernel_notes",
            "r2_cg_tid_ta_mask_pixels",
        ] {
            let prefix = format!("{case}.");
            let mut different = 0;
            for (path, value) in &sdk {
                if !path.starts_with(&prefix) {
                    continue;
                }
                let got = get(&game, path);
                if got != value {
                    assert!(
                        value.starts_with('[')
                            && !value.starts_with("[[")
                            && value.matches(',').count() == 3
                            && got.matches(',').count() == 3,
                        "only 4-channel pixels differ: {path} {value} -> {got}"
                    );
                    different += 1;
                }
            }
            assert_eq!(
                get(&report, &format!("{case}.identical")) == "true",
                different == 0,
                "{case}"
            );
            assert_eq!(
                int(get(&report, &format!("{case}.different_leaves"))),
                different,
                "{case}"
            );
        }
    }

    /// `render_compositor_vectors_game.json` `r2_mask_transition_tid_ta` (identical to the SDK run):
    /// a source over `[20,40,60]`
    /// behind a TID mask whose blue channel steps 0/64/128/255, for several TA / T / layer-alpha
    /// combinations (the engine's masked jobs `0x66` / `0x68`), through `draw_image`'s transition
    /// path. Progress 0 schedules no job and leaves the destination untouched.
    #[test]
    fn mask_transition_tid_ta_matches_0474_compositor_vectors() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/render_compositor_vectors_game.flat.tsv"
        ));
        let mask = [
            0u8, 0, 0, 255, 64, 64, 64, 255, 128, 128, 128, 255, 255, 255, 255, 255,
        ];
        let base = "r2_mask_transition_tid_ta";
        let mut names: Vec<String> = Vec::new();
        for (path, _) in &evidence {
            if let Some(rest) = path.strip_prefix(&format!("{base}.")) {
                if let Some((name, tail)) = rest.split_once('.') {
                    if tail == "params.flag7e" && !names.iter().any(|n| n == name) {
                        names.push(name.to_string());
                    }
                }
            }
        }
        assert_eq!(names.len(), 13);
        let mut checked = 0;
        for name in &names {
            let case = format!("{base}.{name}");
            let field = |key: &str| int(get(&evidence, &format!("{case}.params.{key}")));
            // The evidence records the harness names: `progress` (img+0x7A, the port's `t`) and
            // `softness` (img+0x7C, the port's `ta`).
            let (flag7e, sa, t, ta, la) = (
                field("flag7e") == 1,
                field("src_alpha") as u8,
                field("progress") as i16,
                field("softness") as i16,
                field("layer_a") as i16,
            );
            let want = nested_u8(get(&evidence, &format!("{case}.pixels")));
            let mut dst = Surface::new(4, 1, [20, 40, 60, 255]);
            let source = [220u8, 200, 180, sa].repeat(4);
            draw_image(
                &mut dst,
                ImageRef {
                    width: 4,
                    height: 1,
                    rgba: &source,
                },
                0.0,
                0.0,
                4.0,
                1.0,
                la,
                BlendMode::Normal,
                FilterMode::Point,
                Some(TransitionMask {
                    image: ImageRef {
                        width: 4,
                        height: 1,
                        rgba: &mask,
                    },
                    t,
                    ta,
                    layer_a: la,
                    transform: yu_gfx::MaskTransform {
                        reverse: false,
                        flip_h: false,
                        flip_v: false,
                    },
                }),
                flag7e,
            );
            assert_eq!(dst.rgba, want, "{name}");
            checked += 4;
        }
        assert_eq!(checked, 52);
    }

    #[test]
    fn mask_transition_complete_progress_uses_the_ordinary_blend() {
        let mask = [
            0u8, 0, 0, 255, 64, 64, 64, 255, 128, 128, 128, 255, 255, 255, 255, 255,
        ];
        let source = [255u8; 4].repeat(4);
        let cases: [(i16, bool, [u8; 4]); 4] = [
            (128, false, [128, 128, 128, 255]),
            (256, false, [255, 255, 255, 255]),
            (128, true, [127, 127, 127, 255]),
            (256, true, [255, 255, 255, 255]),
        ];
        for (layer_a, pixel_alpha, expected) in cases {
            let mut dst = Surface::new(4, 1, [0, 0, 0, 255]);
            draw_image(
                &mut dst,
                ImageRef {
                    width: 4,
                    height: 1,
                    rgba: &source,
                },
                0.0,
                0.0,
                4.0,
                1.0,
                layer_a,
                BlendMode::Normal,
                FilterMode::Point,
                Some(TransitionMask {
                    image: ImageRef {
                        width: 4,
                        height: 1,
                        rgba: &mask,
                    },
                    t: 256,
                    ta: 64,
                    layer_a,
                    transform: yu_gfx::MaskTransform {
                        reverse: false,
                        flip_h: false,
                        flip_v: false,
                    },
                }),
                pixel_alpha,
            );
            assert_eq!(
                dst.rgba,
                expected.repeat(4),
                "A={layer_a} alpha={pixel_alpha}"
            );
        }
    }

    /// `p0_transition_mask_vectors.json` `lut_and_polarity.samples`: the masked jobs on a mask
    /// whose channels differ (blue 0/64/128/255, green 0, red complementary). The per-channel job
    /// (`0x66`: opaque layer, softness 1..255) reads each channel's own byte; the alpha job, the
    /// threshold path and the uniform fade read the blue byte for every channel.
    #[test]
    fn transition_mask_channel_reads_match_the_masked_jobs() {
        use crate::test_evidence::{get, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/p0_transition_mask_vectors.flat.tsv"
        ));
        let cases = [
            ("t64_ta64_a256", 64, 64, 256),
            ("t128_ta0_a256", 128, 0, 256),
            ("t128_ta64_a128", 128, 64, 128),
            ("t128_ta64_a256", 128, 64, 256),
            ("t128_ta128_a256", 128, 128, 256),
            ("t128_ta256_a256", 128, 256, 256),
            ("t192_ta64_a256", 192, 64, 256),
        ];
        let mask = [(0u8, 0u8, 255u8), (64, 0, 191), (128, 0, 127), (255, 0, 0)];
        let mut exact = 0;
        for (name, t, ta, la) in cases {
            let want: Vec<[u8; 4]> = nested_u8(get(
                &evidence,
                &format!("lut_and_polarity.samples.{name}.pixels_b_0_64_128_255"),
            ))
            .chunks(4)
            .map(|c| [c[0], c[1], c[2], c[3]])
            .collect();
            for (i, (b, g, r)) in mask.iter().enumerate() {
                let mut dst = Surface::new(1, 1, [60, 40, 20, 255]);
                let source = [180u8, 200, 220, 255];
                let mask_px = [*r, *g, *b, 255];
                draw_image(
                    &mut dst,
                    ImageRef {
                        width: 1,
                        height: 1,
                        rgba: &source,
                    },
                    0.0,
                    0.0,
                    1.0,
                    1.0,
                    la as i16,
                    BlendMode::Normal,
                    FilterMode::Point,
                    Some(TransitionMask {
                        image: ImageRef {
                            width: 1,
                            height: 1,
                            rgba: &mask_px,
                        },
                        t: t as i16,
                        ta: ta as i16,
                        layer_a: la as i16,
                        transform: yu_gfx::MaskTransform {
                            reverse: false,
                            flip_h: false,
                            flip_v: false,
                        },
                    }),
                    false,
                );
                let got = [dst.rgba[2], dst.rgba[1], dst.rgba[0], dst.rgba[3]];
                let delta: Vec<i32> = (0..4)
                    .map(|c| i32::from(got[c]) - i32::from(want[i][c]))
                    .collect();
                if got == want[i] {
                    exact += 1;
                } else {
                    assert!(
                        delta[..3].iter().all(|d| d.abs() <= 1),
                        "{name} mask b={b}: {got:?} vs {:?} ({delta:?})",
                        want[i]
                    );
                }
            }
        }
        assert!(exact >= 14, "most masked pixels are exact (exact={exact})");
    }

    /// `render_compositor_vectors_game.json` `r2_mask_kernel_notes` (identical to the SDK run): the masked
    /// jobs never write alpha
    /// (destination alpha 200 survives), the opaque job reads each colour channel's mask byte when
    /// the softness is 1..255, and the threshold (softness 256) and alpha jobs read byte 0 only.
    #[test]
    fn mask_kernel_notes_match_0474_compositor_vectors() {
        use crate::test_evidence::{get, int, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/render_compositor_vectors_game.flat.tsv"
        ));
        let base = "r2_mask_kernel_notes";
        let mut names: Vec<String> = Vec::new();
        for (path, _) in &evidence {
            if let Some(rest) = path.strip_prefix(&format!("{base}.")) {
                if let Some((name, tail)) = rest.split_once('.') {
                    if tail == "params.flag7e" && !names.iter().any(|n| n == name) {
                        names.push(name.to_string());
                    }
                }
            }
        }
        assert_eq!(names.len(), 5);
        let bgra = |p: [u8; 4]| [p[2], p[1], p[0], p[3]];
        // Gradient mask: B steps 0/64/128/255 while R runs 255..0, so a per-channel read shows.
        // Evidence pixels are BGRA as the engine stores them; the surfaces here are RGBA.
        let gradient = [
            [0u8, 0, 255, 255],
            [64, 0, 191, 255],
            [128, 0, 127, 255],
            [255, 0, 0, 255],
        ]
        .iter()
        .flat_map(|p| bgra(*p))
        .collect::<Vec<u8>>();
        let flat = [
            [0u8, 0, 0, 255],
            [64, 64, 64, 255],
            [128, 128, 128, 255],
            [255, 255, 255, 255],
        ]
        .iter()
        .flatten()
        .copied()
        .collect::<Vec<u8>>();
        for name in &names {
            let case = format!("{base}.{name}");
            let field = |key: &str| int(get(&evidence, &format!("{case}.params.{key}")));
            let (flag7e, sa, t, ta, la) = (
                field("flag7e") == 1,
                field("src_alpha") as u8,
                field("progress") as i16,
                field("softness") as i16,
                field("layer_a") as i16,
            );
            let dst_px = bgra(
                nested_u8(get(&evidence, &format!("{case}.params.dst")))[..4]
                    .try_into()
                    .unwrap(),
            );
            let want = nested_u8(get(&evidence, &format!("{case}.pixels")));
            let mask: &[u8] = if name.contains("gradient") {
                &gradient
            } else {
                &flat
            };
            let mut dst = Surface::new(4, 1, dst_px);
            let source = [180u8, 200, 220, sa].repeat(4);
            draw_image(
                &mut dst,
                ImageRef {
                    width: 4,
                    height: 1,
                    rgba: &source,
                },
                0.0,
                0.0,
                4.0,
                1.0,
                la,
                BlendMode::Normal,
                FilterMode::Point,
                Some(TransitionMask {
                    image: ImageRef {
                        width: 4,
                        height: 1,
                        rgba: mask,
                    },
                    t,
                    ta,
                    layer_a: la,
                    transform: yu_gfx::MaskTransform {
                        reverse: false,
                        flip_h: false,
                        flip_v: false,
                    },
                }),
                flag7e,
            );
            let got: Vec<u8> = dst
                .rgba
                .chunks_exact(4)
                .flat_map(|p| bgra(p.try_into().unwrap()))
                .collect();
            assert_eq!(got, want, "{name}");
        }
    }

    /// `render_compositor_vectors_game.json` `r7_odd_and_1d_surfaces` (game build): a per-pixel-alpha
    /// layer `[110,120,130,128]` over `[10,20,30,255]` on 1x1 / 1x3 / 3x1 / 3x3 groups through
    /// `draw_image` — the MMX pair pixel is `[60,70,80,191]` (the SDK's `0x4020d4` gave `[59,69,79,191]`),
    /// the scalar tail pixel `[60,70,80,255]`.
    #[test]
    fn odd_and_1d_surfaces_match_game_build_compositor_vectors() {
        use crate::test_evidence::{get, nested_u8, rows};
        let evidence = rows(include_str!(
            "../../../../../reverse/evidence/render_compositor_vectors_game.flat.tsv"
        ));
        for key in ["1x1", "1x3", "3x1", "3x3"] {
            let base = format!("r7_odd_and_1d_surfaces.{key}");
            let (w, h): (u32, u32) = {
                let (a, b) = key.split_once('x').unwrap();
                (a.parse().unwrap(), b.parse().unwrap())
            };
            let count = crate::test_evidence::int(get(&evidence, &format!("{base}.count")));
            let pixel0 = nested_u8(get(&evidence, &format!("{base}.pixel0")));
            let last = nested_u8(get(&evidence, &format!("{base}.pixel_last")));
            let mut dst = Surface::new(w, h, [0, 0, 0, 0]);
            let source = [110u8, 120, 130, 128].repeat(count as usize);
            draw_image(
                &mut dst,
                ImageRef {
                    width: w,
                    height: h,
                    rgba: &[10u8, 20, 30, 255].repeat(count as usize),
                },
                0.0,
                0.0,
                f64::from(w),
                f64::from(h),
                256,
                BlendMode::Normal,
                FilterMode::Point,
                None,
                false,
            );
            draw_image(
                &mut dst,
                ImageRef {
                    width: w,
                    height: h,
                    rgba: &source,
                },
                0.0,
                0.0,
                f64::from(w),
                f64::from(h),
                256,
                BlendMode::Normal,
                FilterMode::Point,
                None,
                true,
            );
            assert_eq!(&dst.rgba[..4], &pixel0[..], "{key} pixel 0");
            assert_eq!(
                &dst.rgba[dst.rgba.len() - 4..],
                &last[..],
                "{key} last pixel"
            );
        }
    }

    /// `reverse/evidence/cpu_blend_rows_game.tsv`: the 7x5 group / 5x4 source at (1,1) probe on
    /// the game build, i.e. the scalar head and tail pixels and the row-to-row alignment flip,
    /// through `draw_image` (the job's row calls thread the kernel's mm3 state from a clean start).
    #[test]
    fn draw_image_matches_game_build_compositor_rows() {
        let text = include_str!("../../../../../reverse/evidence/cpu_blend_rows_game.tsv");
        let meta = include_str!("../../../../../reverse/evidence/cpu_blend_rows_game.json");
        assert!(meta.contains("\"group\":[7,5]") && meta.contains("\"src\":[5,4,1,1]"));
        let mut cells: BTreeMap<(i32, i32, i32), Vec<Vec<i32>>> = BTreeMap::new();
        for line in text.lines().skip(1).filter(|line| !line.is_empty()) {
            let row: Vec<i32> = line.split('\t').map(|v| v.parse().unwrap()).collect();
            cells.entry((row[0], row[1], row[2])).or_default().push(row);
        }
        let mut checked = 0;
        for ((m, a, flag7e), rows) in &cells {
            let mode = BlendMode::from_code(i64::from(*m)).unwrap();
            let mut dst = Surface::new(7, 5, [0, 0, 0, 0]);
            let mut source = vec![0u8; 5 * 4 * 4];
            for row in rows {
                let (x, y) = (row[3] as u32, row[4] as u32);
                let swap = |v: &[i32]| [v[2] as u8, v[1] as u8, v[0] as u8, v[3] as u8];
                let d = swap(&row[5..9]);
                let s = swap(&row[9..13]);
                // Every group pixel carries the recorded destination pattern; the source image is
                // the recorded 5x4 block.
                let idx = (((y * 7 + x) * 4) as usize)..(((y * 7 + x) * 4 + 4) as usize);
                dst.rgba[idx].copy_from_slice(&d);
                let sidx = (((y - 1) * 5 + (x - 1)) * 4) as usize
                    ..(((y - 1) * 5 + (x - 1)) * 4 + 4) as usize;
                source[sidx].copy_from_slice(&s);
            }
            draw_image(
                &mut dst,
                ImageRef {
                    width: 5,
                    height: 4,
                    rgba: &source,
                },
                1.0,
                1.0,
                5.0,
                4.0,
                *a as i16,
                mode,
                FilterMode::Point,
                None,
                *flag7e == 1,
            );
            for row in rows {
                let (x, y) = (row[3] as u32, row[4] as u32);
                let want = [row[15] as u8, row[14] as u8, row[13] as u8, row[16] as u8];
                assert_eq!(dst.pixel(x, y).unwrap(), want, "rows {row:?}");
                checked += 1;
            }
        }
        assert_eq!(checked, 1200);
    }

    #[test]
    fn blend_screen_keeps_the_gpu_fixed_function_contract() {
        let dst = [100, 150, 200, 255];
        assert_eq!(
            blend_pixel(dst, [255, 255, 255, 0], 255, 0, BlendMode::Screen),
            dst,
            "a lit quad with texture alpha=0 must not change the screen"
        );

        assert_eq!(
            blend_pixel(dst, [255, 255, 255, 128], 255, 128, BlendMode::Screen),
            [178, 203, 228, 255]
        );

        // `blend_pixel` is the GPU fixed-function contract (SRC_MODE stage reduction + blend
        // state), not the 0.474 CPU kernel: the soft backend draws through `kernels::RowKernel`
        // (RE-EUPHORIA.md §8.2.3 / §15). These values pin the contract itself.
        assert_eq!(
            blend_pixel(
                [0, 0, 0, 0],
                [255, 255, 255, 255],
                128,
                128,
                BlendMode::Screen
            ),
            [128, 128, 128, 128]
        );
        assert_eq!(
            blend_pixel(dst, [80, 120, 200, 255], 128, 128, BlendMode::Screen)[..3],
            [124, 175, 222]
        );
        assert_eq!(
            blend_pixel(dst, [80, 120, 200, 128], 128, 64, BlendMode::Screen)[..3],
            [112, 162, 211]
        );
    }

    #[test]
    fn blend_multiply_and_exclusion_keep_the_gpu_fixed_function_contract() {
        assert_eq!(
            blend_pixel(
                [100, 100, 100, 255],
                [200, 200, 200, 255],
                128,
                128,
                BlendMode::Multiply
            ),
            [89, 89, 89, 128]
        );
        let dst = [100, 150, 200, 255];
        assert_eq!(
            blend_pixel(dst, [80, 120, 200, 255], 128, 128, BlendMode::Multiply)[..3],
            [65, 110, 178]
        );
        assert_eq!(
            blend_pixel(dst, [80, 120, 200, 128], 255, 128, BlendMode::Exclusion)[..3],
            [109, 139, 143]
        );
        assert_eq!(
            blend_pixel(dst, [80, 120, 200, 128], 128, 64, BlendMode::Exclusion)[..3],
            [104, 145, 172]
        );
    }

    #[test]
    fn alpha_clamps_to_255() {
        assert_eq!(layer_alpha(256), 255);
        assert_eq!(layer_alpha(-3), 0);
        assert_eq!(layer_alpha(128), 128);
    }

    #[test]
    fn point_sample_uses_pixel_centers() {
        let tex = Texture {
            width: 2,
            height: 1,
            rgba: vec![255, 0, 0, 255, 0, 255, 0, 255],
        };
        let image = ImageRef::from_texture(&tex);
        let sampled: Vec<u8> = (0..3)
            .map(|dx| sample(image, dx, 0, 3, 1, FilterMode::Point)[1])
            .collect();
        assert_eq!(sampled, vec![0, 255, 255]);
    }

    #[test]
    fn copy_region_blit_places_crop_at_origin() {
        let src = Surface {
            width: 4,
            height: 2,
            rgba: vec![
                1, 0, 0, 255, 1, 0, 0, 255, 2, 0, 0, 255, 2, 0, 0, 255, 1, 0, 0, 255, 1, 0, 0, 255,
                2, 0, 0, 255, 2, 0, 0, 255,
            ],
        };
        let mut dst = Surface::new(4, 2, [0, 0, 0, 0]);
        blit(&src, &mut dst, 2, 0, 3, 1);
        assert_eq!(dst.pixel(0, 0), Some([2, 0, 0, 255]));
        assert_eq!(dst.pixel(1, 0), Some([2, 0, 0, 255]));
        assert_eq!(dst.pixel(2, 0), Some([0, 0, 0, 0]));
    }

    #[test]
    fn shader_transition_bypasses_fixed_stage_reduction() {
        assert_eq!(
            blend_pixel(
                [100, 100, 100, 255],
                [200, 200, 200, 255],
                128,
                128,
                BlendMode::Subtract
            ),
            [61, 61, 61, 127]
        );
        assert_eq!(
            blend_pixel_shader(
                [100, 100, 100, 255],
                [200, 200, 200, 255],
                128,
                BlendMode::Subtract
            ),
            [22, 22, 22, 127]
        );
    }

    const BLEND_GRID: &[([u8; 4], [u8; 4], u8)] = &[
        ([0, 0, 0, 0], [0, 0, 0, 0], 0),
        ([0, 0, 0, 0], [0, 0, 0, 0], 255),
        ([255, 255, 255, 255], [255, 255, 255, 255], 255),
        ([255, 255, 255, 255], [255, 255, 255, 255], 128),
        ([0, 0, 0, 255], [255, 255, 255, 255], 128),
        ([10, 20, 30, 40], [50, 60, 70, 80], 0),
        ([10, 20, 30, 40], [50, 60, 70, 80], 128),
        ([10, 20, 30, 40], [50, 60, 70, 80], 255),
        ([100, 150, 200, 255], [200, 100, 50, 255], 128),
        ([100, 150, 200, 255], [200, 100, 50, 255], 64),
        ([37, 41, 43, 211], [13, 244, 99, 7], 192),
        ([128, 128, 128, 128], [200, 200, 200, 255], 128),
    ];

    fn d3d9_equation_from_state(
        dst: [u8; 4],
        reduced_src: [u8; 3],
        src_alpha: u8,
        state: &yu_gfx::FixedPipelineState,
    ) -> [u8; 4] {
        let q = |v: f64| v.round().clamp(0.0, 255.0) as u8;
        let s: [f64; 4] = [
            f64::from(reduced_src[0]),
            f64::from(reduced_src[1]),
            f64::from(reduced_src[2]),
            f64::from(src_alpha),
        ];
        let d: [f64; 4] = dst.map(f64::from);

        let factor = |kind: yu_gfx::BlendFactor| -> [f64; 4] {
            match kind {
                yu_gfx::BlendFactor::Zero => [0.0; 4],
                yu_gfx::BlendFactor::One => [1.0; 4],
                yu_gfx::BlendFactor::SrcColor => s.map(|c| c / 255.0),
                yu_gfx::BlendFactor::InvSrcColor => s.map(|c| 1.0 - c / 255.0),
                yu_gfx::BlendFactor::SrcAlpha => [s[3] / 255.0; 4],
                yu_gfx::BlendFactor::InvSrcAlpha => [1.0 - s[3] / 255.0; 4],
                yu_gfx::BlendFactor::DestColor => d.map(|c| c / 255.0),
                yu_gfx::BlendFactor::InvDestColor => d.map(|c| 1.0 - c / 255.0),
            }
        };
        let fs = factor(state.src_blend);
        let fd = factor(state.dst_blend);
        let mut out = [0u8; 4];
        for i in 0..4 {
            let v = match state.blend_op {
                yu_gfx::BlendOp::Add => s[i] * fs[i] + d[i] * fd[i],
                yu_gfx::BlendOp::Subtract => s[i] * fs[i] - d[i] * fd[i],
                yu_gfx::BlendOp::RevSubtract => d[i] * fd[i] - s[i] * fs[i],
                yu_gfx::BlendOp::Min => s[i].min(d[i]),
                yu_gfx::BlendOp::Max => s[i].max(d[i]),
            };
            out[i] = q(v);
        }
        out
    }

    #[test]
    fn blend_pixel_matches_generic_d3d9_equation_from_state_table() {
        for mode in BlendMode::ALL {
            assert_eq!(
                supported_blend(mode).is_some(),
                mode.fixed_state().is_some(),
                "mode {} executable set disagrees with the state table",
                mode.code()
            );
            let Some(state) = mode.fixed_state() else {
                continue;
            };
            for &(dst, src, layer_alpha) in BLEND_GRID {
                let src_alpha = mul255(src[3], layer_alpha);
                let got = blend_pixel(dst, src, layer_alpha, src_alpha, mode);
                let a = f64::from(src_alpha) / 255.0;
                let layer = f64::from(layer_alpha) / 255.0;
                let q = |v: f64| v.round().clamp(0.0, 255.0) as u8;
                let (s0, s1, s2) = stage_reduce(src, layer, a, mode);
                let reduced = [q(s0 * 255.0), q(s1 * 255.0), q(s2 * 255.0)];
                let expected = d3d9_equation_from_state(dst, reduced, src_alpha, &state);
                assert_eq!(
                    got,
                    expected,
                    "mode {} dst={dst:?} src={src:?} A={layer_alpha}",
                    mode.code()
                );
            }
        }
    }
}
