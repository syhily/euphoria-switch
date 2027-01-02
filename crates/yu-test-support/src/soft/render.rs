mod draw;
mod image_ref;
mod lifecycle;
mod sample;
mod text;

use std::collections::BTreeMap;
use std::sync::Arc;

pub use draw::DirectNormalDraw;
pub use draw::DrawImageStyle;
pub use draw::FlipMode;
pub use draw::Snapshot;
pub use draw::draw_direct_normal;
pub use draw::draw_image;
pub use image_ref::ImageRef;
pub use image_ref::TransitionMask;
use lifecycle::RenderState;
pub use lifecycle::SoftRenderer;
pub use lifecycle::frame_has_drawable_output;
pub use sample::sample;
use yu_gfx::CompositorFrame;
use yu_gfx::CopyId;
use yu_gfx::Layer;
use yu_gfx::LayerId;
use yu_gfx::Pixels;
use yu_gfx::TextureRef;
use yu_render::core::RenderReport;
use yu_render::core::SOLID_BLACK_PX;
use yu_render::core::Surface;
use yu_render::core::test_support::op_kind;
use yu_render::core::test_support::op_target;
use yu_render::core::test_support::status_reason;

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

pub(crate) fn share_pixels(textures: &BTreeMap<LayerId, Pixels>) -> BTreeMap<LayerId, Pixels> {
    textures
        .iter()
        .map(|(id, pixels)| (id.clone(), pixels.share_as(yu_gfx::HoldKind::LiveSurface)))
        .collect()
}

pub(crate) enum SharedSourceImage {
    Texture(Pixels),
    Surface(Arc<Surface>),
}

impl SharedSourceImage {
    pub(crate) fn image(&self) -> ImageRef<'_> {
        match self {
            Self::Texture(t) => ImageRef::from_texture(t.get()),
            Self::Surface(s) => ImageRef::from_surface(s),
        }
    }
}

pub(super) fn resolve_source_with_override<'a>(
    textures: &'a mut TextureStore,
    snapshots: &'a Snapshots,
    st: &'a RenderState,
    layer: Option<&LayerId>,
    fill: Option<[u8; 4]>,
    texture: &'a TextureRef,
) -> Result<SharedSourceImage, String> {
    if let Some(id) = layer
        && let Some(owned) = st.texture_overrides.get(id)
    {
        return Ok(SharedSourceImage::Texture(
            owned.share_as(yu_gfx::HoldKind::LiveSurface),
        ));
    }
    resolve_source(textures, snapshots, st, fill, texture)
}

fn resolve_source(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    st: &RenderState,
    fill: Option<[u8; 4]>,
    texture: &TextureRef,
) -> Result<SharedSourceImage, String> {
    match texture {
        TextureRef::Asset(key) => textures
            .resolve_shared(key, yu_gfx::HoldKind::Transient)
            .map(SharedSourceImage::Texture)
            .map_err(|diag| diag.code.to_string()),
        TextureRef::Movie { asset, frame } => textures
            .resolve_movie_shared(asset, *frame, yu_gfx::HoldKind::Transient)
            .map(SharedSourceImage::Texture)
            .map_err(|diag| diag.code.to_string()),
        TextureRef::SolidBlack1x1 => Ok(SharedSourceImage::Texture(Pixels::new(Texture {
            width: 1,
            height: 1,
            rgba: fill.unwrap_or(SOLID_BLACK_PX).to_vec(),
        }))),
        TextureRef::Snapshot(copy_id) => snapshots
            .get(copy_id)
            .map(|surface| SharedSourceImage::Surface(Arc::clone(surface.resolve())))
            .ok_or_else(|| "snapshot.unsupported".to_string()),
        TextureRef::Offscreen(id) => st
            .offscreens
            .get(id)
            .map(|surface| SharedSourceImage::Surface(Arc::clone(surface)))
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

fn scaled_dims(layer: &Layer, width: u32, height: u32) -> (f64, f64) {
    let (sx, sy) = layer.affine_scale();
    (f64::from(width) * sx, f64::from(height) * sy)
}
