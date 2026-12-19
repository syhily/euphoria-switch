use yu_gfx::CompositorFrame;
use yu_gfx::Layer;
use yu_gfx::Op;

use crate::core::SOLID_BLACK_PX;
use crate::core::Surface;
use crate::soft::render::ImageRef;
use crate::soft::render::Snapshots;
use crate::soft::render::TextureRef;
use crate::soft::render::draw::draw_image;
use crate::soft::render::draw::image::DrawImageStyle;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::render::lifecycle::pick_filter;
use crate::soft::render::scaled_dims;
use crate::soft::render::status_reason;
use crate::soft::texture::TextureStore;

pub(crate) fn draw_layer(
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
    let mode = layer.blend.engine_effective();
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
                DrawImageStyle {
                    x,
                    y,
                    dest_width: draw_w,
                    dest_height: draw_h,
                    layer_a: layer.alpha,
                    blend: mode,
                    filter,
                    pixel_alpha,
                },
                None,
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
                        DrawImageStyle {
                            x,
                            y,
                            dest_width: f64::from(width) * scale_x,
                            dest_height: f64::from(height) * scale_y,
                            layer_a: layer.alpha,
                            blend: mode,
                            filter,
                            pixel_alpha,
                        },
                        None,
                    );
                }
                st.report.ops_drawn += 1;
            }
            Err(diag) => st.skip_op(op, diag),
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
                        DrawImageStyle {
                            x,
                            y,
                            dest_width: f64::from(width) * scale_x,
                            dest_height: f64::from(height) * scale_y,
                            layer_a: layer.alpha,
                            blend: mode,
                            filter,
                            pixel_alpha,
                        },
                        None,
                    );
                }
                st.report.ops_drawn += 1;
            }
            Err(diag) => st.skip_op(op, diag),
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
                    DrawImageStyle {
                        x,
                        y,
                        dest_width: f64::from(width) * scale_x,
                        dest_height: f64::from(height) * scale_y,
                        layer_a: layer.alpha,
                        blend: mode,
                        filter,
                        pixel_alpha,
                    },
                    None,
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
                    DrawImageStyle {
                        x,
                        y,
                        dest_width: f64::from(width) * scale_x,
                        dest_height: f64::from(height) * scale_y,
                        layer_a: layer.alpha,
                        blend: mode,
                        filter: frame.filter.mag,
                        pixel_alpha,
                    },
                    None,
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
                    DrawImageStyle {
                        x,
                        y,
                        dest_width: f64::from(width) * scale_x,
                        dest_height: f64::from(height) * scale_y,
                        layer_a: layer.alpha,
                        blend: mode,
                        filter,
                        pixel_alpha,
                    },
                    None,
                );
            }
            st.report.ops_drawn += 1;
        }
        TextureRef::None => st.skip_op(op, "texture.none"),
    }
}
