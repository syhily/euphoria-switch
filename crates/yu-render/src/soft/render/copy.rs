use std::sync::Arc;

use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyOp;
use yu_gfx::CopySource;
use yu_gfx::LayerId;
use yu_gfx::PassTarget;
use yu_gfx::ScreenSnapshot;
use yu_gfx::TextDraw;

use crate::core::SOLID_EMPTY;
use crate::core::Surface;
use crate::soft::render::Snapshot;
use crate::soft::render::Snapshots;
use crate::soft::render::TextureRef;
use crate::soft::render::draw::draw_op;
use crate::soft::render::group_surface_size;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::render::text::layer_surface;
use crate::soft::render::text::merge_text_stats;
use crate::soft::render::text::text_images_for_draws;
use crate::soft::texture::Texture;
use crate::soft::texture::TextureStore;

pub(super) fn apply_copy_op(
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
                crate::soft::render::SharedSourceImage::Surface(Arc::new(compose_screen_snapshot(
                    textures, snapshots, frame, snapshot, st,
                )?))
            } else if let Some(surface) = last_screen {
                crate::soft::render::SharedSourceImage::Surface(Arc::new(surface.clone()))
            } else {
                crate::soft::render::SharedSourceImage::Surface(Arc::new(Surface::new(
                    frame.viewport.width,
                    frame.viewport.height,
                    frame.clear.rgba,
                )))
            }
        }
        CopySource::Group(id) => crate::soft::render::SharedSourceImage::Surface(Arc::new(compose_group(
            textures, snapshots, frame, id, st,
        )?)),
        CopySource::Layer(_) if copy.has_frozen_empty_source() => {
            crate::soft::render::SharedSourceImage::Surface(Arc::new(Surface::new(1, 1, SOLID_EMPTY)))
        }
        CopySource::Layer(id) if copy.texts.is_empty() => {
            match crate::soft::render::text::layer_image_shared(
                textures,
                snapshots,
                frame,
                id,
                st,
                copy.source_texture.as_ref(),
            ) {
                Ok(image) => image,
                Err(reason)
                    if copy.blank_if_source_missing
                        && matches!(copy.source_texture, Some(TextureRef::Asset(_)))
                        && reason == crate::core::texture::code::MISSING =>
                {
                    crate::soft::render::SharedSourceImage::Surface(Arc::new(Surface::new(1, 1, SOLID_EMPTY)))
                }
                Err(reason) => return Err(reason),
            }
        }
        CopySource::Layer(id) => {
            let mut surface = layer_surface(textures, snapshots, frame, id, st, copy.source_texture.as_ref())?;
            compose_copy_texts(textures, &mut surface, copy, st);
            crate::soft::render::SharedSourceImage::Surface(Arc::new(surface))
        }
    };

    let image = source.image();
    let (x0, y0, x1, y1) = copy.region.resolve(image.width, image.height);
    let (width, height) = copy
        .output_size(image.width, image.height)
        .ok_or_else(|| "gfx.copy.region.too_large".to_string())?;
    let mut surface = Surface::new(width, height, [0, 0, 0, 0]);
    crate::core::blit_rgba(
        image.width,
        image.height,
        image.rgba,
        &mut surface,
        crate::core::surface::BlitRect { x0, y0, x1, y1 },
    );
    snapshots.insert(copy.id, Snapshot::Ready(Arc::new(surface)));
    Ok(())
}

pub(super) fn compose_copy_texts(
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
    let (composed, stats) = st.text.compose_layer_assets(&base, &copy.texts, None, &images);
    merge_text_stats(&mut st.report, stats);
    if let Some(texture) = composed {
        surface.width = texture.width;
        surface.height = texture.height;
        surface.rgba = texture.rgba;
    } else {
        surface.rgba = base.rgba;
    }
}

pub(super) fn compose_screen_snapshot(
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
    snap_frame.image_probe_order.clone_from(&frame.image_probe_order);
    snap_frame.layers.clone_from(&snapshot.layers);
    snap_frame.passes.clone_from(&snapshot.passes);
    snap_frame.text_draws = snapshot.text_draws.clone();
    snap_frame.text_revisions = snapshot.text_revisions.clone();
    snap_frame.text_layout.clone_from(&snapshot.text_layout);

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
            st.offscreens.insert(id.clone(), std::sync::Arc::new(surface));
        }
        let screen_pass = snap_frame
            .passes
            .iter()
            .find(|pass| matches!(pass.target, PassTarget::Screen))
            .ok_or_else(|| "gfx.copy.screen_snapshot.pass_missing".to_string())?;
        let mut surface = Surface::new(frame.viewport.width, frame.viewport.height, frame.clear.rgba);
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

pub(super) fn compose_group(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    id: &LayerId,
    st: &mut RenderState,
) -> Result<Surface, String> {
    if let Some(surface) = st.offscreens.get(id) {
        return Ok(surface.as_ref().clone());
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
