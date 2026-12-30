pub use yu_gfx::surface::transition::Transition2Params;
pub use yu_gfx::surface::transition::transition2_pixel;
pub use yu_gfx::surface::transition::transition2_weight_table;

use crate::soft::render::ImageRef;
use crate::soft::texture::Texture;

pub fn transition2_into(
    base: Texture,
    from: &Texture,
    to: &Texture,
    mask: &Texture,
    params: Transition2Params,
) -> Texture {
    transition2_into_images(
        base,
        ImageRef::from_texture(from),
        ImageRef::from_texture(to),
        ImageRef::from_texture(mask),
        params,
    )
}

pub(crate) fn transition2_into_images(
    base: Texture,
    from: ImageRef<'_>,
    to: ImageRef<'_>,
    mask: ImageRef<'_>,
    params: Transition2Params,
) -> Texture {
    yu_gfx::surface::transition::transition2_into(base, &from, &to, &mask, params)
}
