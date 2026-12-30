mod apply;
mod base_texture;
mod filters;
mod flip_op;
mod layer_composite;
mod scale_op;
mod source;
mod transition_op;

pub(super) use apply::apply_image_op;
use yu_gfx::surface::RgbaView;
use yu_render::core::Surface;

use crate::soft::texture::Texture;

#[derive(Clone, Copy)]
pub struct ImageRef<'a> {
    pub width: u32,
    pub height: u32,
    pub rgba: &'a [u8],
}

impl RgbaView for ImageRef<'_> {
    fn rgba_width(&self) -> u32 {
        self.width
    }

    fn rgba_height(&self) -> u32 {
        self.height
    }

    fn rgba_bytes(&self) -> &[u8] {
        self.rgba
    }
}

impl<'a> ImageRef<'a> {
    pub fn from_texture(texture: &'a Texture) -> Self {
        Self {
            width: texture.width,
            height: texture.height,
            rgba: &texture.rgba,
        }
    }

    pub(super) fn from_surface(surface: &'a Surface) -> Self {
        Self {
            width: surface.width,
            height: surface.height,
            rgba: &surface.rgba,
        }
    }

    pub(super) fn pixel(&self, x: u32, y: u32) -> [u8; 4] {
        let i = ((y as usize) * (self.width as usize) + x as usize) * 4;
        [self.rgba[i], self.rgba[i + 1], self.rgba[i + 2], self.rgba[i + 3]]
    }
}

#[derive(Clone, Copy)]
pub struct TransitionMask<'a> {
    pub image: ImageRef<'a>,
    pub t: i16,
    pub ta: i16,
    pub layer_a: i16,
    pub transform: yu_gfx::MaskTransform,
}
