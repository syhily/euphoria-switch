use core::mem::size_of;

use euphoria_switch::deko3d::ffi::DkBlendFactor;
use euphoria_switch::deko3d::ffi::DkBlendOp;
use euphoria_switch::deko3d::ffi::DkBlendState;
use euphoria_switch::deko3d::ffi::DkCmdBufMaker;
use euphoria_switch::deko3d::ffi::DkColorState;
use euphoria_switch::deko3d::ffi::DkColorWriteState;
use euphoria_switch::deko3d::ffi::DkCompareOp;
use euphoria_switch::deko3d::ffi::DkDepthStencilState;
use euphoria_switch::deko3d::ffi::DkDeviceMaker;
use euphoria_switch::deko3d::ffi::DkDsSource;
use euphoria_switch::deko3d::ffi::DkFace;
use euphoria_switch::deko3d::ffi::DkFilter;
use euphoria_switch::deko3d::ffi::DkImage;
use euphoria_switch::deko3d::ffi::DkImageFormat;
use euphoria_switch::deko3d::ffi::DkImageLayoutMaker;
use euphoria_switch::deko3d::ffi::DkImageSwizzle;
use euphoria_switch::deko3d::ffi::DkImageType;
use euphoria_switch::deko3d::ffi::DkImageView;
use euphoria_switch::deko3d::ffi::DkLogicOp;
use euphoria_switch::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use euphoria_switch::deko3d::ffi::DkMemBlockFlags_GpuCached;
use euphoria_switch::deko3d::ffi::DkMemBlockMaker;
use euphoria_switch::deko3d::ffi::DkMipFilter;
use euphoria_switch::deko3d::ffi::DkMsMode;
use euphoria_switch::deko3d::ffi::DkMultisampleState;
use euphoria_switch::deko3d::ffi::DkQueueFlags_Compute;
use euphoria_switch::deko3d::ffi::DkQueueFlags_EnableZcull;
use euphoria_switch::deko3d::ffi::DkQueueFlags_Graphics;
use euphoria_switch::deko3d::ffi::DkQueueFlags_MediumPrio;
use euphoria_switch::deko3d::ffi::DkQueueMaker;
use euphoria_switch::deko3d::ffi::DkRasterizerState;
use euphoria_switch::deko3d::ffi::DkSampler;
use euphoria_switch::deko3d::ffi::DkSamplerReduction;
use euphoria_switch::deko3d::ffi::DkShaderMaker;
use euphoria_switch::deko3d::ffi::DkSwapchainMaker;
use euphoria_switch::deko3d::ffi::DkWrapMode;
use euphoria_switch::deko3d::ffi::make_image_handle;
use euphoria_switch::deko3d::ffi::make_texture_handle;

#[test]
fn handles_pack_image_and_sampler_slots() {
    assert_eq!(make_image_handle(u32::MAX), 0x000f_ffff);
    assert_eq!(make_image_handle(0x1234_5678), 0x0004_5678);
    assert_eq!(make_texture_handle(0x000a_bcde, 0x123), 0x123a_bcde);
    assert_eq!(make_texture_handle(0, 0), 0);
}

#[test]
fn maker_defaults_match_c_header_values() {
    let dm = DkDeviceMaker::defaults();
    assert!(dm.userData.is_null());
    assert!(dm.cbDebug.is_none() && dm.cbAlloc.is_none() && dm.cbFree.is_none());
    assert_eq!(dm.flags, 0);

    let mm = DkMemBlockMaker::defaults(core::ptr::null_mut(), 4096);
    assert_eq!(mm.size, 4096);
    assert_eq!(mm.flags, DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached);

    let cm = DkCmdBufMaker::defaults(core::ptr::null_mut());
    assert!(cm.userData.is_null() && cm.cbAddMem.is_none());

    let qm = DkQueueMaker::defaults(core::ptr::null_mut());
    assert_eq!(
        qm.flags,
        DkQueueFlags_Graphics | DkQueueFlags_Compute | DkQueueFlags_MediumPrio | DkQueueFlags_EnableZcull
    );
    assert_eq!(qm.flushThreshold, qm.commandMemorySize / 8);
    assert_eq!(qm.perWarpScratchMemorySize, 4 * 512);

    let sm = DkShaderMaker::defaults(core::ptr::null_mut(), 512);
    assert_eq!(sm.codeOffset, 512);
    assert_eq!(sm.programId, 0);
    assert!(sm.control.is_null());

    let lm = DkImageLayoutMaker::defaults(core::ptr::null_mut());
    assert_eq!(lm.type_, DkImageType::DkImageType_2D);
    assert_eq!(lm.format, DkImageFormat::DkImageFormat_None);
    assert_eq!(lm.msMode, DkMsMode::DkMsMode_1x);
    assert_eq!(lm.mipLevels, 1);
    // SAFETY: stride union is initialized with pitchStride by defaults().
    let pitch = unsafe { lm.__bindgen_anon_1.pitchStride };
    assert_eq!(pitch, 0);
}

#[test]
fn image_view_and_sampler_defaults_match_c_header_values() {
    let image = DkImage::default();
    let view = DkImageView::defaults(core::ptr::from_ref(&image));
    assert_eq!(view.pImage, core::ptr::from_ref(&image));
    assert_eq!(view.type_, DkImageType::DkImageType_None);
    assert_eq!(
        view.swizzle,
        [
            DkImageSwizzle::DkImageSwizzle_Red,
            DkImageSwizzle::DkImageSwizzle_Green,
            DkImageSwizzle::DkImageSwizzle_Blue,
            DkImageSwizzle::DkImageSwizzle_Alpha,
        ]
    );
    assert_eq!(view.dsSource, DkDsSource::DkDsSource_Depth);

    let s = DkSampler::default();
    assert_eq!(s.minFilter, DkFilter::DkFilter_Nearest);
    assert_eq!(s.magFilter, DkFilter::DkFilter_Nearest);
    assert_eq!(s.mipFilter, DkMipFilter::DkMipFilter_None);
    assert_eq!(s.wrapMode, [DkWrapMode::DkWrapMode_Repeat; 3]);
    assert_eq!(s.lodClampMax, 1000.0);
    assert!(!s.compareEnable);
    assert_eq!(s.compareOp, DkCompareOp::DkCompareOp_Less);
    assert_eq!(s.maxAnisotropy, 1.0);
    assert_eq!(s.reductionMode, DkSamplerReduction::DkSamplerReduction_WeightedAverage);

    let sw = DkSwapchainMaker::defaults(core::ptr::null_mut(), core::ptr::null_mut(), core::ptr::null(), 3);
    assert_eq!(sw.numImages, 3);
}

#[test]
fn bitfield_setters_isolate_their_bit_ranges() {
    let mut r = DkRasterizerState::default();
    r.set_cullMode(DkFace::DkFace_Front);
    r.set_depthBiasEnableMask(5);
    assert_eq!(r.cullMode(), DkFace::DkFace_Front);
    assert_eq!(r.depthBiasEnableMask(), 5);
    assert_eq!(r.rasterizerEnable(), 1);
    assert_eq!(r.polygonSmoothEnableMask(), 0);

    let mut ms = DkMultisampleState::default();
    assert_eq!(ms.mode(), DkMsMode::DkMsMode_1x);
    assert_eq!(ms.sampleLocations, [0x8888_8888; 4]);
    ms.set_alphaToCoverageEnable(1);
    assert_eq!(ms.alphaToCoverageEnable(), 1);
    assert_eq!(ms.alphaToCoverageDither(), 1);

    let mut c = DkColorState::default();
    assert_eq!(c.blendEnableMask(), 0);
    assert_eq!(c.logicOp(), DkLogicOp::DkLogicOp_Copy);
    c.set_blend_enabled(2, true);
    assert_eq!(c.blendEnableMask(), 4);
    c.set_blend_enabled(2, false);
    assert_eq!(c.blendEnableMask(), 0);

    let mut cw = DkColorWriteState::default();
    assert_eq!(cw.masks, u32::MAX);
    cw.set_mask(1, 0x5);
    assert_eq!(cw.masks, 0xffff_ff5f);

    let mut b = DkBlendState::default();
    b.set_ops(DkBlendOp::DkBlendOp_Sub, DkBlendOp::DkBlendOp_Min);
    assert_eq!(b.colorBlendOp(), DkBlendOp::DkBlendOp_Sub);
    assert_eq!(b.alphaBlendOp(), DkBlendOp::DkBlendOp_Min);
    b.set_factors(
        DkBlendFactor::DkBlendFactor_One,
        DkBlendFactor::DkBlendFactor_Zero,
        DkBlendFactor::DkBlendFactor_SrcColor,
        DkBlendFactor::DkBlendFactor_DstColor,
    );
    assert_eq!(b.srcColorBlendFactor(), DkBlendFactor::DkBlendFactor_One);
    assert_eq!(b.dstColorBlendFactor(), DkBlendFactor::DkBlendFactor_Zero);
    assert_eq!(b.srcAlphaBlendFactor(), DkBlendFactor::DkBlendFactor_SrcColor);
    assert_eq!(b.dstAlphaBlendFactor(), DkBlendFactor::DkBlendFactor_DstColor);

    let ds = DkDepthStencilState::default();
    // SAFETY: DkDepthStencilState is #[repr(C)] eight bytes of bitfield storage with no padding.
    let words = unsafe { core::mem::transmute::<DkDepthStencilState, [u32; 2]>(ds) };
    assert_eq!(words, [0x0000_0023, 0x8131_8131]);
    assert_eq!(size_of::<DkDepthStencilState>(), 8);
}
