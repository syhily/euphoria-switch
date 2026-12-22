use std::mem::size_of;

use euphoria_switch::deko3d::ffi::DkBlendFactor;
use euphoria_switch::deko3d::ffi::DkBlendOp;
use euphoria_switch::deko3d::ffi::DkBlendState;
use euphoria_switch::deko3d::ffi::DkColorState;
use euphoria_switch::deko3d::ffi::DkColorWriteState;
use euphoria_switch::deko3d::ffi::DkCompareOp;
use euphoria_switch::deko3d::ffi::DkCoverageModulation;
use euphoria_switch::deko3d::ffi::DkDepthStencilState;
use euphoria_switch::deko3d::ffi::DkFace;
use euphoria_switch::deko3d::ffi::DkFrontFace;
use euphoria_switch::deko3d::ffi::DkLogicOp;
use euphoria_switch::deko3d::ffi::DkMsMode;
use euphoria_switch::deko3d::ffi::DkMultisampleState;
use euphoria_switch::deko3d::ffi::DkPolygonMode;
use euphoria_switch::deko3d::ffi::DkProvokingVertex;
use euphoria_switch::deko3d::ffi::DkRasterizerState;
use euphoria_switch::deko3d::ffi::DkStencilOp;
use euphoria_switch::deko3d::inline::dkBlendStateDefaults;
use euphoria_switch::deko3d::inline::dkBlendStateSetFactors;
use euphoria_switch::deko3d::inline::dkBlendStateSetOps;
use euphoria_switch::deko3d::inline::dkColorStateDefaults;
use euphoria_switch::deko3d::inline::dkColorStateSetBlendEnable;
use euphoria_switch::deko3d::inline::dkColorWriteStateDefaults;
use euphoria_switch::deko3d::inline::dkColorWriteStateSetMask;
use euphoria_switch::deko3d::inline::dkDepthStencilStateDefaults;
use euphoria_switch::deko3d::inline::dkMultisampleStateDefaults;
use euphoria_switch::deko3d::inline::dkNsToTimestamp;
use euphoria_switch::deko3d::inline::dkRasterizerStateDefaults;
use euphoria_switch::deko3d::inline::dkTimestampToNs;

fn resulting_words<T>(fill: u8, apply: impl FnOnce(*mut T)) -> Vec<u32> {
    let mut bytes = vec![fill; size_of::<T>()];
    apply(bytes.as_mut_ptr().cast());
    bytes
        .as_chunks::<4>()
        .0
        .iter()
        .map(|chunk| u32::from_le_bytes(*chunk))
        .collect()
}

#[test]
fn rasterizer_defaults_fill_back_faces_defined_counter_clockwise() {
    let state = &mut unsafe { core::mem::zeroed::<DkRasterizerState>() };
    unsafe { dkRasterizerStateDefaults(state) };
    assert_eq!(state.rasterizerEnable(), 1);
    assert_eq!(state.depthClampEnable(), 0);
    assert_eq!(state.fillRectangleEnable(), 0);
    assert_eq!(state.polygonModeFront(), DkPolygonMode::DkPolygonMode_Fill);
    assert_eq!(state.polygonModeBack(), DkPolygonMode::DkPolygonMode_Fill);
    assert_eq!(state.cullMode(), DkFace::DkFace_Back);
    assert_eq!(state.frontFace(), DkFrontFace::DkFrontFace_CCW);
    assert_eq!(state.provokingVertex(), DkProvokingVertex::DkProvokingVertex_Last);
    assert_eq!(state.polygonSmoothEnableMask(), 0);
    assert_eq!(state.depthBiasEnableMask(), 0);
}

#[test]
fn rasterizer_defaults_keep_the_unnamed_high_bits() {
    let words = resulting_words::<DkRasterizerState>(0xff, |state| unsafe { dkRasterizerStateDefaults(state) });
    assert_eq!(words, [0xfffe_0751]);
}

#[test]
fn multisample_defaults_dither_coverage_at_the_default_sample_locations() {
    let state = &mut unsafe { core::mem::zeroed::<DkMultisampleState>() };
    unsafe { dkMultisampleStateDefaults(state) };
    assert_eq!(state.mode(), DkMsMode::DkMsMode_1x);
    assert_eq!(state.rasterizerMode(), DkMsMode::DkMsMode_1x);
    assert_eq!(state.alphaToCoverageEnable(), 0);
    assert_eq!(state.alphaToCoverageDither(), 1);
    assert_eq!(state.coverageToColorEnable(), 0);
    assert_eq!(state.coverageToColorOutput(), 0);
    assert_eq!(
        state.coverageModulation(),
        DkCoverageModulation::DkCoverageModulation_None
    );
    assert_eq!(state.sampleLocations, [0x8888_8888; 4]);

    let words = resulting_words::<DkMultisampleState>(0xff, |state| unsafe { dkMultisampleStateDefaults(state) });
    assert_eq!(words[0], 0xffff_c080, "the 18 unnamed high bits are left alone");
}

#[test]
fn color_state_defaults_copy_without_blending_or_alpha_test() {
    let state = &mut unsafe { core::mem::zeroed::<DkColorState>() };
    unsafe { dkColorStateDefaults(state) };
    assert_eq!(state.blendEnableMask(), 0);
    assert_eq!(state.logicOp(), DkLogicOp::DkLogicOp_Copy);
    assert_eq!(state.alphaCompareOp(), DkCompareOp::DkCompareOp_Always);

    let words = resulting_words::<DkColorState>(0xff, |state| unsafe { dkColorStateDefaults(state) });
    assert_eq!(words, [0xfff8_0300], "the 12 unnamed high bits are left alone");
}

#[test]
fn color_state_blend_enable_sets_and_clears_single_bits() {
    let words = resulting_words::<DkColorState>(0x00, |state| unsafe { dkColorStateSetBlendEnable(state, 0, true) });
    assert_eq!(words, [0x1]);
    let words = resulting_words::<DkColorState>(0x00, |state| unsafe { dkColorStateSetBlendEnable(state, 5, true) });
    assert_eq!(words, [0x20]);
    let words = resulting_words::<DkColorState>(0xff, |state| unsafe { dkColorStateSetBlendEnable(state, 3, false) });
    assert_eq!(words, [0xffff_fff7]);
}

#[test]
fn color_write_defaults_enable_every_channel_and_set_mask_replaces_one_nibble() {
    let words = resulting_words::<DkColorWriteState>(0x00, |state| unsafe { dkColorWriteStateDefaults(state) });
    assert_eq!(words, [u32::MAX]);

    let words = resulting_words::<DkColorWriteState>(0x00, |state| unsafe { dkColorWriteStateSetMask(state, 1, 0xa) });
    assert_eq!(words, [0x0000_00a0]);
    let words = resulting_words::<DkColorWriteState>(0xff, |state| unsafe { dkColorWriteStateSetMask(state, 7, 0x5) });
    assert_eq!(words, [0x5fff_ffff]);
}

#[test]
fn blend_defaults_are_straight_alpha_blending() {
    let state = &mut unsafe { core::mem::zeroed::<DkBlendState>() };
    unsafe { dkBlendStateDefaults(state) };
    assert_eq!(state.colorBlendOp(), DkBlendOp::DkBlendOp_Add);
    assert_eq!(state.srcColorBlendFactor(), DkBlendFactor::DkBlendFactor_SrcAlpha);
    assert_eq!(state.dstColorBlendFactor(), DkBlendFactor::DkBlendFactor_InvSrcAlpha);
    assert_eq!(state.alphaBlendOp(), DkBlendOp::DkBlendOp_Add);
    assert_eq!(state.srcAlphaBlendFactor(), DkBlendFactor::DkBlendFactor_One);
    assert_eq!(state.dstAlphaBlendFactor(), DkBlendFactor::DkBlendFactor_Zero);

    let words = resulting_words::<DkBlendState>(0x00, |state| unsafe { dkBlendStateDefaults(state) });
    assert_eq!(words, [0x0108_8c29]);
}

#[test]
fn blend_set_ops_and_set_factors_only_touch_their_own_fields() {
    let words = resulting_words::<DkBlendState>(0x00, |state| unsafe {
        dkBlendStateSetOps(state, DkBlendOp::DkBlendOp_RevSub, DkBlendOp::DkBlendOp_Max)
    });
    assert_eq!(words, [0x0002_8003]);

    let words = resulting_words::<DkBlendState>(0xff, |state| unsafe {
        dkBlendStateSetFactors(
            state,
            DkBlendFactor::DkBlendFactor_DstColor,
            DkBlendFactor::DkBlendFactor_One,
            DkBlendFactor::DkBlendFactor_Zero,
            DkBlendFactor::DkBlendFactor_SrcColor,
        )
    });
    assert_eq!(words, [0xc307_844f]);
}

#[test]
fn depth_stencil_defaults_test_depth_and_keep_replace_stencil() {
    let state = &mut unsafe { core::mem::zeroed::<DkDepthStencilState>() };
    unsafe { dkDepthStencilStateDefaults(state) };
    assert_eq!(state.depthTestEnable(), 1);
    assert_eq!(state.depthWriteEnable(), 1);
    assert_eq!(state.stencilTestEnable(), 0);
    assert_eq!(state.depthCompareOp(), DkCompareOp::DkCompareOp_Less);
    assert_eq!(state.stencilFrontFailOp(), DkStencilOp::DkStencilOp_Keep);
    assert_eq!(state.stencilFrontPassOp(), DkStencilOp::DkStencilOp_Replace);
    assert_eq!(state.stencilFrontDepthFailOp(), DkStencilOp::DkStencilOp_Keep);
    assert_eq!(state.stencilFrontCompareOp(), DkCompareOp::DkCompareOp_Always);
    assert_eq!(state.stencilBackFailOp(), DkStencilOp::DkStencilOp_Keep);
    assert_eq!(state.stencilBackPassOp(), DkStencilOp::DkStencilOp_Replace);
    assert_eq!(state.stencilBackDepthFailOp(), DkStencilOp::DkStencilOp_Keep);
    assert_eq!(state.stencilBackCompareOp(), DkCompareOp::DkCompareOp_Always);

    let words = resulting_words::<DkDepthStencilState>(0x00, |state| unsafe { dkDepthStencilStateDefaults(state) });
    assert_eq!(words, [0x0000_0023, 0x8131_8131]);
    let words = resulting_words::<DkDepthStencilState>(0xff, |state| unsafe { dkDepthStencilStateDefaults(state) });
    assert_eq!(words, [0xffff_ff2b, 0x8131_8131]);
}

#[test]
fn timestamps_convert_between_gpu_ticks_and_nanoseconds() {
    assert_eq!(unsafe { dkTimestampToNs(0x1_2345_6789) }, 7_953_643_139);
    assert_eq!(unsafe { dkNsToTimestamp(0x9_8765_4321) }, 25_145_097_919);
    assert_eq!(unsafe { dkTimestampToNs(0) }, 0);
    assert_eq!(unsafe { dkNsToTimestamp(0) }, 0);
}
