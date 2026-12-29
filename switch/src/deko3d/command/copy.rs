use wgpu_hal as hal;

use crate::deko3d::Buffer;
use crate::deko3d::DkCopyBuf;
use crate::deko3d::DkDsSource;
use crate::deko3d::DkImageRect;
use crate::deko3d::Texture;
use crate::deko3d::ffi::DkCmdBuf;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::dkCmdBufCopyBufferToImage;
use crate::deko3d::ffi::dkCmdBufCopyImageToBuffer;

pub(super) fn subresource_view(tex: &Texture, base: &hal::TextureCopyBase, is_3d: bool) -> DkImageView {
    let mut view = DkImageView::defaults(&*tex.image);
    view.mipLevelOffset = base.mip_level as u8;
    view.mipLevelCount = 1;

    if !is_3d && tex.layers > 1 {
        view.layerOffset = base.array_layer as u16;
        view.layerCount = 1;
    }
    if base.aspect == hal::FormatAspects::STENCIL {
        view.dsSource = DkDsSource::DkDsSource_Stencil;
    }
    view
}

fn buffer_side(buffer: &Buffer, tex: &Texture, copy: &hal::BufferTextureCopy) -> (DkCopyBuf, u64) {
    let buf = DkCopyBuf::from_texel_layout(
        tex.format,
        copy.buffer_layout,
        copy.size.width,
        copy.size.height,
        copy.texture_base.aspect == hal::FormatAspects::STENCIL,
        buffer.gpu + copy.buffer_layout.offset,
    );
    (buf, u64::from(buf.imageHeight))
}

pub(super) unsafe fn copy_buffer_texture<T>(cmd: DkCmdBuf, buffer: &Buffer, tex: &Texture, regions: T, to_texture: bool)
where
    T: Iterator<Item = hal::BufferTextureCopy>,
{
    let is_3d = tex.is_3d();
    for copy in regions {
        let (mut side, per_image) = buffer_side(buffer, tex, &copy);
        let o = copy.texture_base.origin;
        let layers = if is_3d { 1 } else { copy.size.depth };
        for layer in 0..layers {
            let mut base = copy.texture_base.clone();
            base.array_layer += layer;
            let view = subresource_view(tex, &base, is_3d);
            let rect = DkImageRect {
                x: o.x,
                y: o.y,
                z: if is_3d { o.z } else { 0 },
                width: copy.size.width,
                height: copy.size.height,
                depth: if is_3d { copy.size.depth } else { 1 },
            };
            // SAFETY: wgpu-hal guarantees valid non-overlapping copy regions and live buffers and image views.
            unsafe {
                if to_texture {
                    dkCmdBufCopyBufferToImage(cmd, &side, &view, &rect, 0);
                } else {
                    dkCmdBufCopyImageToBuffer(cmd, &view, &rect, &side, 0);
                }
            }
            side.addr += per_image;
        }
    }
}
