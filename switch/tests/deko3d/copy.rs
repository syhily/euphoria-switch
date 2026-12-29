use euphoria_switch::deko3d::ffi::DkCopyBuf;
use wgpu_types as wgt;

fn from_layout(
    format: wgt::TextureFormat,
    layout: wgt::TexelCopyBufferLayout,
    width: u32,
    height: u32,
    stencil_only: bool,
) -> (u32, u32) {
    let b = DkCopyBuf::from_texel_layout(format, layout, width, height, stencil_only, 0);
    (b.rowLength, b.imageHeight)
}

#[test]
fn uncompressed_default_pitch_and_layer_stride_match_block_rows() {
    let layout = wgt::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: None,
        rows_per_image: None,
    };
    let (row, image) = from_layout(wgt::TextureFormat::Rgba8Unorm, layout, 33, 17, false);
    assert_eq!(row, 33 * 4);
    assert_eq!(image, 33 * 4 * 17);
}
#[test]
fn explicit_bytes_per_row_is_measured_in_bytes() {
    let layout = wgt::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(512),
        rows_per_image: None,
    };
    let (row, image) = from_layout(wgt::TextureFormat::Rgba8Unorm, layout, 100, 10, false);
    assert_eq!(row, 512);
    assert_eq!(image, 5120);
}
#[test]
fn compressed_rows_per_image_is_already_block_rows() {
    let layout = wgt::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: Some(64),
        rows_per_image: Some(4),
    };
    let (row, image) = from_layout(wgt::TextureFormat::Bc3RgbaUnorm, layout, 64, 16, false);
    assert_eq!(row, 64);
    assert_eq!(image, 256);
}
#[test]
fn compressed_default_pitch_counts_blocks_not_pixels() {
    let layout = wgt::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: None,
        rows_per_image: None,
    };
    let (row, image) = from_layout(wgt::TextureFormat::Bc1RgbaUnorm, layout, 32, 16, false);
    assert_eq!(row, 8 * 8);
    assert_eq!(image, 64 * 4);
}
#[test]
fn stencil_only_copy_uses_stencil_aspect_block_size() {
    let layout = wgt::TexelCopyBufferLayout {
        offset: 0,
        bytes_per_row: None,
        rows_per_image: None,
    };
    let (row_all, _) = from_layout(wgt::TextureFormat::Depth24PlusStencil8, layout, 64, 4, false);
    let (row_stencil, _) = from_layout(wgt::TextureFormat::Depth24PlusStencil8, layout, 64, 4, true);
    assert_eq!(row_all, 64 * 4);
    assert_eq!(row_stencil, 64);
}
