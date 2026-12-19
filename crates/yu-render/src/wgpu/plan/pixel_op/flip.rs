use yu_gfx::ImageAction;
use yu_gfx::ImageOp;
use yu_gfx::LayerId;

use crate::wgpu::LayerSurfaces;
use crate::wgpu::surfaces::Content;
use crate::wgpu::surfaces::Contents;

pub(crate) fn apply_flip_op(
    surfaces: &mut LayerSurfaces,
    contents: &mut Contents,
    target: &LayerId,
    image: &ImageOp,
    source: Content,
) -> Result<bool, String> {
    {
        if matches!(image.action, ImageAction::Horizontal | ImageAction::Vertical) {
            let mut uv = source.uv;
            match image.action {
                ImageAction::Horizontal => uv.swap(0, 2),
                _ => uv.swap(1, 3),
            }
            let hash = surfaces.bump_hash();
            let content = Content {
                tex: source.tex,
                uv,
                width: source.width,
                height: source.height,
                bilinear: false,
                display: source.display,
                hash,
            };
            contents.remove(target);
            surfaces.set_sampled(target, content.clone());
            contents.insert(target.clone(), content);
            return Ok(true);
        }
    }
    Ok(false)
}
