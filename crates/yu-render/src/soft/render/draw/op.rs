use yu_gfx::CompositorFrame;
use yu_gfx::Op;

use super::layer::draw_layer;
use crate::core::Surface;
use crate::soft::render::ImageRef;
use crate::soft::render::Snapshots;
use crate::soft::render::TransitionMask;
use crate::soft::render::draw::draw_image;
use crate::soft::render::draw::image::DrawImageStyle;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::render::lifecycle::pick_filter;
use crate::soft::render::resolve_source_with_override;
use crate::soft::render::scaled_dims;
use crate::soft::render::status_reason;
use crate::soft::render::text::apply_layer_text;
use crate::soft::texture::TextureStore;

pub(crate) fn draw_op(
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
            let mode = group.layer.blend.engine_effective();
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
                    DrawImageStyle {
                        x,
                        y,
                        dest_width: draw_w,
                        dest_height: draw_h,
                        layer_a: group.layer.alpha,
                        blend: mode,
                        filter,
                        pixel_alpha: group.layer.alpha_aware,
                    },
                    None,
                );
            }
            st.report.ops_drawn += 1;
        }
        Op::Transition(transition) => draw_transition(textures, snapshots, frame, op, transition, dst, st),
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

pub(crate) fn draw_transition(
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
    let mode = layer.blend.engine_effective();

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
        None => resolve_source_with_override(textures, snapshots, st, transition.to_layer.as_ref(), mask_fill, to),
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
        DrawImageStyle {
            x,
            y,
            dest_width: draw_w,
            dest_height: draw_h,
            layer_a: layer.alpha,
            blend: mode,
            filter,
            pixel_alpha: layer.alpha_aware,
        },
        Some(TransitionMask {
            image: mask_ref,
            t: transition.t,
            ta: transition.ta,
            layer_a: layer.alpha,
            transform: transition.mask_transform,
        }),
    );
    st.report.ops_drawn += 1;
}
