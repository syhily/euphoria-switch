use yu_diag::Diag;
use yu_gfx::GfxState;
use yu_gfx::LayerCapture;
use yu_gfx::SizeU32;
use yu_gfx::TextureRef;
use yu_model::event::CapturedImage;
use yu_render::core::Surface;
use yu_render::core::Texture;
use yu_render::core::scale_region_display;

use crate::capture::GfxCapture;
use crate::capture::intended_size;

impl LayerCapture for GfxCapture {
    fn capture(&mut self, state: &mut GfxState, id: &[u8]) -> Result<Option<CapturedImage>, Diag> {
        self.textures_mut().begin_frame();
        let parsed = yu_gfx::path::normalize(id, None, false);
        let Some(layer) = state.tree.layer(&parsed.path).cloned() else {
            return Ok(None);
        };
        let texture = layer.texture.clone();

        if matches!(texture, TextureRef::None | TextureRef::Offscreen(_)) {
            return Ok(None);
        }

        let size = intended_size(state, &layer);
        let mut catch_up = None;
        if state.layer_needs_catch_up(&parsed.path)
            && let Some(texture) = state.processed_layer_pixels(&parsed.path)
        {
            catch_up = Some(Surface {
                width: texture.get().width,
                height: texture.get().height,
                rgba: texture.get().rgba.clone(),
            });
        }
        let frozen = state.layer_surface(&parsed.path);
        let surface = if catch_up.is_some() {
            catch_up
        } else {
            match &texture {
                _ if frozen.is_some() => frozen.as_ref().map(Surface::read_frozen).transpose()?,
                TextureRef::Asset(key) => self.textures_mut().resolve(key).ok().map(|texture| Surface {
                    width: texture.width,
                    height: texture.height,
                    rgba: texture.rgba.clone(),
                }),
                TextureRef::Movie { asset, frame } => {
                    self.textures_mut()
                        .resolve_movie(asset, *frame)
                        .ok()
                        .map(|texture| Surface {
                            width: texture.width,
                            height: texture.height,
                            rgba: texture.rgba.clone(),
                        })
                }
                TextureRef::SolidBlack1x1 => {
                    if let (None, Some((width, height))) = (layer.fill, size) {
                        if !(1..=128 * 1024 * 1024 / 4).contains(&(u64::from(width) * u64::from(height))) {
                            return Ok(None);
                        }
                        return Ok(Some(CapturedImage {
                            width,
                            height,
                            rgba: Surface::new(width, height, [0, 0, 0, 255]).rgba,
                        }));
                    }
                    log::warn!(
                        target: "yu-engine",
                        "[caption] SAVE[ID] target {} is the 1x1 black placeholder \
                         (COPY missing?) layer_texture={:?}",
                        parsed.path.display(),
                        texture
                    );
                    Some(Surface::new(1, 1, [0, 0, 0, 255]))
                }
                TextureRef::Snapshot(copy_id) => state
                    .surfaces
                    .frozen_surface(*copy_id)
                    .map(Surface::read_frozen)
                    .transpose()?,
                TextureRef::None | TextureRef::Offscreen(_) => None,
            }
        };
        let surface = surface.map(|surface| match size {
            Some((width, height))
                if width > 1 && height > 1 && (width != surface.width || height != surface.height) =>
            {
                let src = Texture {
                    width: surface.width,
                    height: surface.height,
                    rgba: surface.rgba,
                };
                let region = (0, 0, i64::from(src.width) - 1, i64::from(src.height) - 1);
                let scaled = scale_region_display(&src, width, height, Some(region), true);
                Surface {
                    width: scaled.width,
                    height: scaled.height,
                    rgba: scaled.rgba,
                }
            }
            _ => surface,
        });
        Ok(surface.map(|surface| CapturedImage {
            width: surface.width,
            height: surface.height,
            rgba: surface.rgba,
        }))
    }

    fn restore(&mut self, state: &mut GfxState, id: &[u8], image: &CapturedImage) -> Result<bool, Diag> {
        if image.rgba.len() != image.len_bytes() || image.len_bytes() == 0 {
            return Ok(false);
        }
        let parsed = yu_gfx::path::normalize(id, None, false);
        Ok(state.install_captured(
            &parsed.path,
            SizeU32 {
                width: image.width,
                height: image.height,
            },
            image.rgba.clone(),
        ))
    }
}
