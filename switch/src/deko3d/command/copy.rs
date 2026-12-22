use wgpu_hal as hal;

use crate::deko3d::Buffer;
use crate::deko3d::DkCopyBuf;
use crate::deko3d::DkDsSource;
use crate::deko3d::DkImageRect;
use crate::deko3d::Texture;
use crate::deko3d::dkImageViewDefaults;
use crate::deko3d::ffi::DkCmdBuf;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::dkCmdBufCopyBufferToImage;
use crate::deko3d::ffi::dkCmdBufCopyImageToBuffer;

pub(super) fn subresource_view(tex: &Texture, base: &hal::TextureCopyBase, is_3d: bool) -> DkImageView {
    let mut view = unsafe { core::mem::zeroed::<DkImageView>() };
    unsafe { dkImageViewDefaults(&mut view, &*tex.image) };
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
    let format = tex.format;
    let (bw, bh) = format.block_dimensions();
    let mem_block = format
        .block_copy_size(Some(copy.texture_base.aspect.map()))
        .unwrap_or(4) as u64;
    let row = copy
        .buffer_layout
        .bytes_per_row
        .map_or_else(|| copy.size.width.div_ceil(bw) as u64 * mem_block, u64::from);
    let rows = copy
        .buffer_layout
        .rows_per_image
        .map_or_else(|| copy.size.height.div_ceil(bh), |r| r.div_ceil(bh)) as u64;
    let image = row * rows;
    (
        DkCopyBuf {
            addr: buffer.gpu + copy.buffer_layout.offset,
            rowLength: row as u32,
            imageHeight: image as u32,
        },
        image,
    )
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
