use yu_gfx::CompositorFrame;
use yu_gfx::ImageTargetBase;
use yu_gfx::LayerId;
use yu_gfx::TextureRef;

use crate::soft::render::Snapshots;
use crate::soft::render::solid_fill_texture_with;
use crate::soft::texture::Texture;
use crate::soft::texture::TextureStore;

pub(crate) fn base_texture(
    textures: &mut TextureStore,
    snapshots: &Snapshots,
    frame: &CompositorFrame,
    target: &LayerId,
    fallback: Option<&TextureRef>,
    recorded: Option<&ImageTargetBase>,
    solid_size: Option<(u32, u32)>,
) -> Result<Texture, String> {
    let layer = frame.layers.iter().find(|layer| &layer.id == target).map(AsRef::as_ref);

    let (texture, fill, explicit_size) =
        crate::core::texture::select_base_texture(layer, fallback, recorded, solid_size)
            .map_err(|d| d.code.to_string())?;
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
