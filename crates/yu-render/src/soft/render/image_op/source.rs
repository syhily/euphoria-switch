use std::rc::Rc;

use yu_gfx::CompositorFrame;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::soft::render::SharedSourceImage;
use crate::soft::render::Snapshots;
use crate::soft::render::lifecycle::RenderState;
use crate::soft::render::text::compose_source_texts;
use crate::soft::render::text::layer_image_shared;
use crate::soft::render::text::source_text_base_key;
use crate::soft::texture::Texture;
use crate::soft::texture::TextureStore;

pub(crate) struct SourceSurfaceQuery<'p> {
    pub id: &'p LayerId,
    pub fallback: Option<&'p TextureRef>,
    pub texts: &'p [yu_gfx::TextDraw],
    pub texts_signature: u64,
}

pub(crate) fn image_source_shared(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    st: &mut RenderState,
    params: SourceSurfaceQuery<'_>,
) -> Result<SharedSourceImage, String> {
    let SourceSurfaceQuery {
        id,
        fallback,
        texts,
        texts_signature,
    } = params;
    match layer_image_shared(textures, snapshots, frame, id, st, fallback)? {
        SharedSourceImage::Texture(tex) => {
            if texts.is_empty() {
                return Ok(SharedSourceImage::Texture(tex));
            }
            let base_key = source_text_base_key(frame, st, id, fallback);
            compose_source_texts(textures, st, id, tex, base_key, texts, texts_signature)
                .map(SharedSourceImage::Texture)
        }
        shared => {
            if texts.is_empty() {
                return Ok(shared);
            }
            let base_key = source_text_base_key(frame, st, id, fallback);
            let img = shared.image();
            let tex = Rc::new(Texture {
                width: img.width,
                height: img.height,
                rgba: img.rgba.to_vec(),
            });
            compose_source_texts(textures, st, id, tex, base_key, texts, texts_signature)
                .map(SharedSourceImage::Texture)
        }
    }
}
