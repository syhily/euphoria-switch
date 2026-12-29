#![cfg(all(feature = "gpu", not(feature = "gpu-probe")))]
#![allow(clippy::unwrap_used)]

use euphoria_switch::deko3d::conv;
use euphoria_switch::deko3d::ffi::DkImageFormat;
use euphoria_switch::deko3d::ffi::DkImageType;
use euphoria_switch::deko3d::ffi::DkMsMode;
use wgpu_types as wgt;

#[test]
fn key_color_and_depth_and_bc_formats_map_to_expected_deko3d_enums() {
    assert_eq!(
        conv::dk_format(wgt::TextureFormat::Rgba8Unorm),
        Some(DkImageFormat::DkImageFormat_RGBA8_Unorm)
    );
    assert_eq!(
        conv::dk_format(wgt::TextureFormat::Bgra8Unorm),
        Some(DkImageFormat::DkImageFormat_BGRA8_Unorm)
    );
    assert_eq!(
        conv::dk_format(wgt::TextureFormat::Rgba8UnormSrgb),
        Some(DkImageFormat::DkImageFormat_RGBA8_Unorm_sRGB)
    );
    assert_eq!(
        conv::dk_format(wgt::TextureFormat::Bc1RgbaUnorm),
        Some(DkImageFormat::DkImageFormat_RGBA_BC1)
    );
    assert_eq!(
        conv::dk_format(wgt::TextureFormat::Bc3RgbaUnorm),
        Some(DkImageFormat::DkImageFormat_RGBA_BC3)
    );
    assert_eq!(
        conv::dk_format(wgt::TextureFormat::Bc7RgbaUnorm),
        Some(DkImageFormat::DkImageFormat_RGBA_BC7_Unorm)
    );
    assert_eq!(
        conv::dk_format(wgt::TextureFormat::Depth24Plus),
        Some(DkImageFormat::DkImageFormat_Z24X8)
    );
    assert_eq!(
        conv::dk_format(wgt::TextureFormat::Depth32Float),
        Some(DkImageFormat::DkImageFormat_ZF32)
    );
    assert_eq!(
        conv::dk_format(wgt::TextureFormat::Stencil8),
        Some(DkImageFormat::DkImageFormat_S8)
    );

    let all_fmts = [
        wgt::TextureFormat::R8Unorm,
        wgt::TextureFormat::Rg8Unorm,
        wgt::TextureFormat::Rgba16Float,
        wgt::TextureFormat::Rgba32Float,
        wgt::TextureFormat::Rg11b10Ufloat,
        wgt::TextureFormat::Rgb9e5Ufloat,
    ];
    for f in all_fmts {
        assert!(conv::dk_format(f).is_some(), "{f:?} should map");
    }
}

#[test]
fn multisample_mode_mapping_covers_1x_2x_4x_8x_and_fallback() {
    assert_eq!(conv::ms_mode(1), DkMsMode::DkMsMode_1x);
    assert_eq!(conv::ms_mode(2), DkMsMode::DkMsMode_2x);
    assert_eq!(conv::ms_mode(4), DkMsMode::DkMsMode_4x);
    assert_eq!(conv::ms_mode(8), DkMsMode::DkMsMode_8x);
    assert_eq!(conv::ms_mode(16), DkMsMode::DkMsMode_1x);
}

#[test]
fn view_dimension_mapping_preserves_multisample_and_array_flags() {
    assert_eq!(
        conv::view_type(wgt::TextureViewDimension::D2, false),
        DkImageType::DkImageType_2D
    );
    assert_eq!(
        conv::view_type(wgt::TextureViewDimension::D2, true),
        DkImageType::DkImageType_2DMS
    );
    assert_eq!(
        conv::view_type(wgt::TextureViewDimension::D2Array, true),
        DkImageType::DkImageType_2DMSArray
    );
    assert_eq!(
        conv::view_type(wgt::TextureViewDimension::D2Array, false),
        DkImageType::DkImageType_2DArray
    );
    assert_eq!(
        conv::view_type(wgt::TextureViewDimension::D3, false),
        DkImageType::DkImageType_3D
    );
    assert_eq!(
        conv::view_type(wgt::TextureViewDimension::Cube, false),
        DkImageType::DkImageType_Cubemap
    );
}
