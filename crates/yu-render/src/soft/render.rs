mod copy;
mod draw;
mod image_op;
mod lifecycle;
mod sample;
mod text;

use std::collections::BTreeMap;
use std::collections::BTreeSet;
use std::rc::Rc;
use std::sync::Arc;

use copy::apply_copy_op;
use copy::compose_group;
use draw::OwnedImage;
pub use draw::Snapshot;
use draw::axis_sample;
pub use draw::draw_direct_normal;
pub use draw::draw_image;
use draw::draw_op;
pub use image_op::ImageRef;
pub use image_op::TransitionMask;
use image_op::apply_image_op;
use lifecycle::RenderState;
pub use lifecycle::SoftRenderer;
pub use lifecycle::frame_has_drawable_output;
use lifecycle::pick_filter;
pub use sample::sample;
use sample::sample_subpixel;
use text::apply_layer_text;
use text::compose_source_texts;
use text::layer_surface;
use text::merge_text_stats;
use text::source_text_base_key;
use text::text_images_for_draws;
use yu_gfx::BlendMode;
use yu_gfx::Clear;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::CopyOp;
use yu_gfx::CopySource;
use yu_gfx::FilterMode;
use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::ImageTargetBase;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Op;
use yu_gfx::OpStatus;
use yu_gfx::PassTarget;
use yu_gfx::ScreenSnapshot;
use yu_gfx::TextDraw;
use yu_gfx::TextureRef;
use yu_gfx::surface::composite::blend_pixel_shader;
use yu_gfx::surface::composite::layer_alpha;
use yu_gfx::surface::composite::mul255;
use yu_gfx::surface::kernels::RowKernel;

use crate::core::ImageCacheKey;
use crate::core::ImageOpSig;
use crate::core::ImageSource;
use crate::core::RenderReport;
use crate::core::SOLID_BLACK_PX;
use crate::core::SOLID_EMPTY;
use crate::core::SizeSource;
use crate::core::SkippedOp;
use crate::core::Surface;
use crate::core::blit;
use crate::soft::imageop::apply_horizontal;
use crate::soft::imageop::apply_meido;
use crate::soft::imageop::apply_rect_paint;
use crate::soft::imageop::apply_resize;
use crate::soft::imageop::apply_reverse;
use crate::soft::imageop::apply_trim;
use crate::soft::imageop::apply_vertical;
use crate::soft::text::TextComposer;
use crate::soft::text::TextPaintStats;
use crate::soft::text::layer_base;
use crate::soft::text::layer_base_dims;
use crate::soft::text::text_base_key;
use crate::soft::text::texture_content_hash;
use crate::soft::texture::Texture;
use crate::soft::texture::TextureStore;

#[derive(Clone, Debug)]
pub struct RenderOutput {
    pub surface: Arc<Surface>,
    pub report: RenderReport,
}

impl std::ops::Deref for Snapshot {
    type Target = Surface;
    fn deref(&self) -> &Surface {
        self.resolve()
    }
}

pub(crate) type Snapshots = BTreeMap<CopyId, Snapshot>;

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

pub fn supported_blend(mode: BlendMode) -> Option<BlendMode> {
    Some(mode.engine_effective())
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

fn scaled_dims(layer: &Layer, width: u32, height: u32) -> (f64, f64) {
    let (sx, sy) = layer.affine_scale();
    (f64::from(width) * sx, f64::from(height) * sy)
}
