use yu_render::core::SOLID_EMPTY;
pub use yu_render::core::text::ComposeCacheEntry;
pub use yu_render::core::text::ComposedLayer;
pub use yu_render::core::text::FaceFallback;
pub use yu_render::core::text::FaceKey;
pub use yu_render::core::text::GlyphPlacement;
pub use yu_render::core::text::LayerComposeInput;
pub use yu_render::core::text::TextComposer;
pub use yu_render::core::text::TextPaintStats;
pub use yu_render::core::text::TextRect;
pub use yu_render::core::text::content_hash_rgba;
pub use yu_render::core::text::text_base_key;
pub use yu_render::core::text::texture_content_hash;

use crate::soft::texture::Texture;

pub fn layer_base(
    textures: &mut crate::soft::texture::TextureStore,
    snapshots: &crate::soft::render::Snapshots,
    layer: &yu_gfx::Layer,
) -> Result<Texture, String> {
    match &layer.texture {
        yu_gfx::TextureRef::Movie { asset, frame } => textures
            .resolve_movie(asset, *frame)
            .cloned()
            .map_err(|d| d.code.to_string()),
        yu_gfx::TextureRef::Asset(key) => textures.resolve(key).cloned().map_err(|d| d.code.to_string()),
        yu_gfx::TextureRef::SolidBlack1x1 => {
            let px = layer.fill.unwrap_or(SOLID_EMPTY);
            match layer.image_size() {
                Some(size) if size.width > 0 && size.height > 0 => Ok(Texture {
                    width: size.width,
                    height: size.height,
                    rgba: px.repeat((size.width as usize) * (size.height as usize)),
                }),
                _ => Ok(Texture {
                    width: 1,
                    height: 1,
                    rgba: px.to_vec(),
                }),
            }
        }
        yu_gfx::TextureRef::None => {
            let size = layer
                .image_size()
                .ok_or_else(|| "text.layer_size_unknown".to_string())?;
            Ok(Texture {
                width: size.width,
                height: size.height,
                rgba: vec![0; (size.width as usize) * (size.height as usize) * 4],
            })
        }
        yu_gfx::TextureRef::Snapshot(copy_id) => snapshots
            .get(copy_id)
            .map(|surface| Texture {
                width: surface.width,
                height: surface.height,
                rgba: surface.rgba.clone(),
            })
            .ok_or_else(|| "text.layer_snapshot_missing".to_string()),
        yu_gfx::TextureRef::Offscreen(_) => Err("text.layer_source_unsupported".to_string()),
    }
}

pub fn layer_base_dims(
    textures: &mut crate::soft::texture::TextureStore,
    snapshots: &crate::soft::render::Snapshots,
    layer: &yu_gfx::Layer,
) -> Result<(u32, u32), String> {
    match &layer.texture {
        yu_gfx::TextureRef::Movie { asset, frame } => textures
            .resolve_movie(asset, *frame)
            .map(|t| (t.width, t.height))
            .map_err(|d| d.code.to_string()),
        yu_gfx::TextureRef::Asset(key) => textures
            .resolve(key)
            .map(|t| (t.width, t.height))
            .map_err(|d| d.code.to_string()),
        yu_gfx::TextureRef::SolidBlack1x1 => Ok(layer.image_size().map_or((1, 1), |size| (size.width, size.height))),
        yu_gfx::TextureRef::None => layer
            .image_size()
            .map(|size| (size.width, size.height))
            .ok_or_else(|| "text.layer_size_unknown".to_string()),
        yu_gfx::TextureRef::Snapshot(copy_id) => snapshots
            .get(copy_id)
            .map(|surface| surface.dimensions())
            .ok_or_else(|| "text.layer_snapshot_missing".to_string()),
        yu_gfx::TextureRef::Offscreen(_) => Err("text.layer_source_unsupported".to_string()),
    }
}
