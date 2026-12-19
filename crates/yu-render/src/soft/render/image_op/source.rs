use yu_gfx::CompositorFrame;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::core::Surface;
use crate::soft::render::Snapshots;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::render::text::compose_source_texts;
use crate::soft::render::text::layer_surface;
use crate::soft::render::text::source_text_base_key;
use crate::soft::texture::Texture;
use crate::soft::texture::TextureStore;
#[allow(clippy::too_many_arguments)]
pub(crate) fn image_source_surface(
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
