use crate::deko3d::ffi::DkBlendFactor;
use crate::deko3d::ffi::DkBlendOp;
use crate::deko3d::ffi::DkBlendState;
use crate::deko3d::ffi::DkColorState;
use crate::deko3d::ffi::DkColorWriteState;
use crate::deko3d::ffi::DkCompareOp;
use crate::deko3d::ffi::DkCoverageModulation;
use crate::deko3d::ffi::DkDepthStencilState;
use crate::deko3d::ffi::DkFace;
use crate::deko3d::ffi::DkFrontFace;
use crate::deko3d::ffi::DkLogicOp;
use crate::deko3d::ffi::DkMsMode;
use crate::deko3d::ffi::DkMultisampleState;
use crate::deko3d::ffi::DkPolygonMode;
use crate::deko3d::ffi::DkProvokingVertex;
use crate::deko3d::ffi::DkRasterizerState;
use crate::deko3d::ffi::DkStencilOp;

/// # Safety
/// `state` must be a non-null pointer to a valid, writable `DkRasterizerState`.
pub unsafe fn dkRasterizerStateDefaults(state: *mut DkRasterizerState) {
    (*state).set_rasterizerEnable(1);
    (*state).set_depthClampEnable(0);
    (*state).set_fillRectangleEnable(0);
    (*state).set_polygonModeFront(DkPolygonMode::DkPolygonMode_Fill);
    (*state).set_polygonModeBack(DkPolygonMode::DkPolygonMode_Fill);
    (*state).set_cullMode(DkFace::DkFace_Back);
    (*state).set_frontFace(DkFrontFace::DkFrontFace_CCW);
    (*state).set_provokingVertex(DkProvokingVertex::DkProvokingVertex_Last);
    (*state).set_polygonSmoothEnableMask(0);
    (*state).set_depthBiasEnableMask(0);
}

/// # Safety
/// `state` must be a non-null pointer to a valid, writable `DkMultisampleState`.
pub unsafe fn dkMultisampleStateDefaults(state: *mut DkMultisampleState) {
    (*state).set_mode(DkMsMode::DkMsMode_1x);
    (*state).set_rasterizerMode(DkMsMode::DkMsMode_1x);
    (*state).set_alphaToCoverageEnable(0);
    (*state).set_alphaToCoverageDither(1);
    (*state).set_coverageToColorEnable(0);
    (*state).set_coverageToColorOutput(0);
    (*state).set_coverageModulation(DkCoverageModulation::DkCoverageModulation_None);
    (*state).sampleLocations = [0x88888888; 4];
}

/// # Safety
/// `state` must be a non-null pointer to a valid, writable `DkColorState`.
pub unsafe fn dkColorStateDefaults(state: *mut DkColorState) {
    (*state).set_blendEnableMask(0x00);
    (*state).set_logicOp(DkLogicOp::DkLogicOp_Copy);
    (*state).set_alphaCompareOp(DkCompareOp::DkCompareOp_Always);
}

/// # Safety
/// `state` must be a non-null pointer to a valid, writable `DkColorState`.
pub unsafe fn dkColorStateSetBlendEnable(state: *mut DkColorState, id: u32, enable: bool) {
    let mask = (*state).blendEnableMask();
    let bit = 1u32 << id;
    (*state).set_blendEnableMask(if enable { mask | bit } else { mask & !bit });
}

/// # Safety
/// `state` must be a non-null pointer to a valid, writable `DkColorWriteState`.
pub unsafe fn dkColorWriteStateDefaults(state: *mut DkColorWriteState) {
    (*state).masks = u32::MAX;
}

/// # Safety
/// `state` must be a non-null pointer to a valid, writable `DkColorWriteState`.
pub unsafe fn dkColorWriteStateSetMask(state: *mut DkColorWriteState, id: u32, colorWriteMask: u32) {
    let shift = id * 4;
    (*state).masks = ((*state).masks & !(0xfu32 << shift)) | ((colorWriteMask & 0xf) << shift);
}

/// # Safety
/// `state` must be a non-null pointer to a valid, writable `DkBlendState`.
pub unsafe fn dkBlendStateDefaults(state: *mut DkBlendState) {
    (*state).set_colorBlendOp(DkBlendOp::DkBlendOp_Add);
    (*state).set_srcColorBlendFactor(DkBlendFactor::DkBlendFactor_SrcAlpha);
    (*state).set_dstColorBlendFactor(DkBlendFactor::DkBlendFactor_InvSrcAlpha);
    (*state).set_alphaBlendOp(DkBlendOp::DkBlendOp_Add);
    (*state).set_srcAlphaBlendFactor(DkBlendFactor::DkBlendFactor_One);
    (*state).set_dstAlphaBlendFactor(DkBlendFactor::DkBlendFactor_Zero);
}

/// # Safety
/// `state` must be a non-null pointer to a valid, writable `DkBlendState`.
pub unsafe fn dkBlendStateSetOps(state: *mut DkBlendState, colorBlendOp: DkBlendOp, alphaBlendOp: DkBlendOp) {
    (*state).set_colorBlendOp(colorBlendOp);
    (*state).set_alphaBlendOp(alphaBlendOp);
}

/// # Safety
/// `state` must be a non-null pointer to a valid, writable `DkBlendState`.
pub unsafe fn dkBlendStateSetFactors(
    state: *mut DkBlendState,
    srcColorBlendFactor: DkBlendFactor,
    dstColorBlendFactor: DkBlendFactor,
    srcAlphaBlendFactor: DkBlendFactor,
    dstAlphaBlendFactor: DkBlendFactor,
) {
    (*state).set_srcColorBlendFactor(srcColorBlendFactor);
    (*state).set_dstColorBlendFactor(dstColorBlendFactor);
    (*state).set_srcAlphaBlendFactor(srcAlphaBlendFactor);
    (*state).set_dstAlphaBlendFactor(dstAlphaBlendFactor);
}

/// # Safety
/// `state` must be a non-null pointer to a valid, writable `DkDepthStencilState`.
pub unsafe fn dkDepthStencilStateDefaults(state: *mut DkDepthStencilState) {
    (*state).set_depthTestEnable(1);
    (*state).set_depthWriteEnable(1);
    (*state).set_stencilTestEnable(0);
    (*state).set_depthCompareOp(DkCompareOp::DkCompareOp_Less);
    (*state).set_stencilFrontFailOp(DkStencilOp::DkStencilOp_Keep);
    (*state).set_stencilFrontPassOp(DkStencilOp::DkStencilOp_Replace);
    (*state).set_stencilFrontDepthFailOp(DkStencilOp::DkStencilOp_Keep);
    (*state).set_stencilFrontCompareOp(DkCompareOp::DkCompareOp_Always);
    (*state).set_stencilBackFailOp(DkStencilOp::DkStencilOp_Keep);
    (*state).set_stencilBackPassOp(DkStencilOp::DkStencilOp_Replace);
    (*state).set_stencilBackDepthFailOp(DkStencilOp::DkStencilOp_Keep);
    (*state).set_stencilBackCompareOp(DkCompareOp::DkCompareOp_Always);
}

/// # Safety
/// Must follow the deko3d C inline API contract.
pub unsafe fn dkTimestampToNs(ts: u64) -> u64 {
    ts.wrapping_mul(625) / 384
}

/// # Safety
/// Must follow the deko3d C inline API contract.
pub unsafe fn dkNsToTimestamp(ns: u64) -> u64 {
    ns.wrapping_mul(384) / 625
}
