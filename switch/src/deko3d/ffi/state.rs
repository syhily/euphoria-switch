#![allow(
    clippy::enum_variant_names,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]

use crate::deko3d::ffi::enums::DkBlendFactor;
use crate::deko3d::ffi::enums::DkBlendOp;
use crate::deko3d::ffi::enums::DkCompareOp;
use crate::deko3d::ffi::enums::DkCoverageModulation;
use crate::deko3d::ffi::enums::DkFace;
use crate::deko3d::ffi::enums::DkFilter;
use crate::deko3d::ffi::enums::DkFrontFace;
use crate::deko3d::ffi::enums::DkLogicOp;
use crate::deko3d::ffi::enums::DkMipFilter;
use crate::deko3d::ffi::enums::DkMsMode;
use crate::deko3d::ffi::enums::DkPolygonMode;
use crate::deko3d::ffi::enums::DkProvokingVertex;
use crate::deko3d::ffi::enums::DkSamplerReduction;
use crate::deko3d::ffi::enums::DkStencilOp;
use crate::deko3d::ffi::enums::DkVtxAttribSize;
use crate::deko3d::ffi::enums::DkVtxAttribType;
use crate::deko3d::ffi::enums::DkWrapMode;
use crate::deko3d::ffi::types::DkBorderColor;

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkSampler {
    pub minFilter: DkFilter,
    pub magFilter: DkFilter,
    pub mipFilter: DkMipFilter,
    pub wrapMode: [DkWrapMode; 3],
    pub lodClampMin: f32,
    pub lodClampMax: f32,
    pub lodBias: f32,
    pub lodSnap: f32,
    pub compareEnable: bool,
    pub compareOp: DkCompareOp,
    pub borderColor: [DkBorderColor; 4],
    pub maxAnisotropy: f32,
    pub reductionMode: DkSamplerReduction,
}

impl Default for DkSampler {
    fn default() -> Self {
        Self {
            minFilter: DkFilter::DkFilter_Nearest,
            magFilter: DkFilter::DkFilter_Nearest,
            mipFilter: DkMipFilter::DkMipFilter_None,
            wrapMode: [DkWrapMode::DkWrapMode_Repeat; 3],
            lodClampMin: 0.0,
            lodClampMax: 1000.0,
            lodBias: 0.0,
            lodSnap: 0.0,
            compareEnable: false,
            compareOp: DkCompareOp::DkCompareOp_Less,
            borderColor: [DkBorderColor { value_ui: 0 }; 4],
            maxAnisotropy: 1.0,
            reductionMode: DkSamplerReduction::DkSamplerReduction_WeightedAverage,
        }
    }
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkColorWriteState {
    pub masks: u32,
}

impl DkColorWriteState {
    pub fn set_mask(&mut self, id: u32, mask: u32) {
        let shift = id * 4;
        self.masks = (self.masks & !(0xfu32 << shift)) | ((mask & 0xf) << shift);
    }
}

impl Default for DkColorWriteState {
    fn default() -> Self {
        Self { masks: u32::MAX }
    }
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkRasterizerState {
    pub bits: u32,
}

impl DkRasterizerState {
    fn set_bits(&mut self, offset: u32, width: u32, val: u32) {
        let mask = ((1u32 << width) - 1) << offset;
        self.bits = (self.bits & !mask) | ((val << offset) & mask);
    }
    #[inline]
    pub fn set_rasterizerEnable(&mut self, val: u32) {
        self.set_bits(0, 1, val);
    }
    #[inline]
    pub fn set_depthClampEnable(&mut self, val: u32) {
        self.set_bits(1, 1, val);
    }
    #[inline]
    pub fn set_fillRectangleEnable(&mut self, val: u32) {
        self.set_bits(2, 1, val);
    }
    #[inline]
    pub fn set_polygonModeFront(&mut self, val: DkPolygonMode) {
        self.set_bits(3, 2, val as u32);
    }
    #[inline]
    pub fn set_polygonModeBack(&mut self, val: DkPolygonMode) {
        self.set_bits(5, 2, val as u32);
    }
    #[inline]
    pub fn set_cullMode(&mut self, val: DkFace) {
        self.set_bits(7, 2, val as u32);
    }
    #[inline]
    pub fn set_frontFace(&mut self, val: DkFrontFace) {
        self.set_bits(9, 1, val as u32);
    }
    #[inline]
    pub fn set_provokingVertex(&mut self, val: DkProvokingVertex) {
        self.set_bits(10, 1, val as u32);
    }
    #[inline]
    pub fn set_polygonSmoothEnableMask(&mut self, val: u32) {
        self.set_bits(11, 3, val);
    }
    #[inline]
    pub fn set_depthBiasEnableMask(&mut self, val: u32) {
        self.set_bits(14, 3, val);
    }
}

impl Default for DkRasterizerState {
    fn default() -> Self {
        let mut s = Self { bits: 0 };
        s.set_rasterizerEnable(1);
        s.set_depthClampEnable(0);
        s.set_fillRectangleEnable(0);
        s.set_polygonModeFront(DkPolygonMode::DkPolygonMode_Fill);
        s.set_polygonModeBack(DkPolygonMode::DkPolygonMode_Fill);
        s.set_cullMode(DkFace::DkFace_Back);
        s.set_frontFace(DkFrontFace::DkFrontFace_CCW);
        s.set_provokingVertex(DkProvokingVertex::DkProvokingVertex_Last);
        s.set_polygonSmoothEnableMask(0);
        s.set_depthBiasEnableMask(0);
        s
    }
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkMultisampleState {
    pub bits: u32,
    pub sampleLocations: [u32; 4],
}

impl DkMultisampleState {
    fn set_bits(&mut self, offset: u32, width: u32, val: u32) {
        let mask = ((1u32 << width) - 1) << offset;
        self.bits = (self.bits & !mask) | ((val << offset) & mask);
    }
    #[inline]
    pub fn set_mode(&mut self, val: DkMsMode) {
        self.set_bits(0, 3, val as u32);
    }
    #[inline]
    pub fn set_rasterizerMode(&mut self, val: DkMsMode) {
        self.set_bits(3, 3, val as u32);
    }
    #[inline]
    pub fn set_alphaToCoverageEnable(&mut self, val: u32) {
        self.set_bits(6, 1, val);
    }
    #[inline]
    pub fn set_alphaToCoverageDither(&mut self, val: u32) {
        self.set_bits(7, 1, val);
    }
    #[inline]
    pub fn set_coverageToColorEnable(&mut self, val: u32) {
        self.set_bits(8, 1, val);
    }
    #[inline]
    pub fn set_coverageToColorOutput(&mut self, val: u32) {
        self.set_bits(9, 3, val);
    }
    #[inline]
    pub fn set_coverageModulation(&mut self, val: DkCoverageModulation) {
        self.set_bits(12, 2, val as u32);
    }
}

impl Default for DkMultisampleState {
    fn default() -> Self {
        let mut s = Self {
            bits: 0,
            sampleLocations: [0x8888_8888; 4],
        };
        s.set_mode(DkMsMode::DkMsMode_1x);
        s.set_rasterizerMode(DkMsMode::DkMsMode_1x);
        s.set_alphaToCoverageEnable(0);
        s.set_alphaToCoverageDither(1);
        s.set_coverageToColorEnable(0);
        s.set_coverageToColorOutput(0);
        s.set_coverageModulation(DkCoverageModulation::DkCoverageModulation_None);
        s
    }
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkColorState {
    pub bits: u32,
}

impl DkColorState {
    fn set_bits(&mut self, offset: u32, width: u32, val: u32) {
        let mask = ((1u32 << width) - 1) << offset;
        self.bits = (self.bits & !mask) | ((val << offset) & mask);
    }
    #[inline]
    pub fn set_blendEnableMask(&mut self, val: u32) {
        self.set_bits(0, 8, val);
    }
    #[inline]
    pub fn blendEnableMask(&self) -> u32 {
        self.bits & 255
    }
    #[inline]
    pub fn set_logicOp(&mut self, val: DkLogicOp) {
        self.set_bits(8, 8, val as u32);
    }
    #[inline]
    pub fn set_alphaCompareOp(&mut self, val: DkCompareOp) {
        self.set_bits(16, 4, val as u32);
    }
    pub fn set_blend_enabled(&mut self, id: u32, enabled: bool) {
        let mask = 1u32 << id;
        let current = self.blendEnableMask();
        self.set_blendEnableMask(if enabled { current | mask } else { current & !mask });
    }
}

impl Default for DkColorState {
    fn default() -> Self {
        let mut s = Self { bits: 0 };
        s.set_blendEnableMask(0);
        s.set_logicOp(DkLogicOp::DkLogicOp_Copy);
        s.set_alphaCompareOp(DkCompareOp::DkCompareOp_Always);
        s
    }
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkBlendState {
    pub bits: u32,
}

impl DkBlendState {
    fn set_bits(&mut self, offset: u32, width: u32, val: u32) {
        let mask = ((1u32 << width) - 1) << offset;
        self.bits = (self.bits & !mask) | ((val << offset) & mask);
    }
    #[inline]
    pub fn set_colorBlendOp(&mut self, val: DkBlendOp) {
        self.set_bits(0, 3, val as u32);
    }
    #[inline]
    pub fn set_srcColorBlendFactor(&mut self, val: DkBlendFactor) {
        self.set_bits(3, 6, val as u32);
    }
    #[inline]
    pub fn set_dstColorBlendFactor(&mut self, val: DkBlendFactor) {
        self.set_bits(9, 6, val as u32);
    }
    #[inline]
    pub fn set_alphaBlendOp(&mut self, val: DkBlendOp) {
        self.set_bits(15, 3, val as u32);
    }
    #[inline]
    pub fn set_srcAlphaBlendFactor(&mut self, val: DkBlendFactor) {
        self.set_bits(18, 6, val as u32);
    }
    #[inline]
    pub fn set_dstAlphaBlendFactor(&mut self, val: DkBlendFactor) {
        self.set_bits(24, 6, val as u32);
    }
    pub fn set_ops(&mut self, color_op: DkBlendOp, alpha_op: DkBlendOp) {
        self.set_colorBlendOp(color_op);
        self.set_alphaBlendOp(alpha_op);
    }
    pub fn set_factors(
        &mut self,
        src_color: DkBlendFactor,
        dst_color: DkBlendFactor,
        src_alpha: DkBlendFactor,
        dst_alpha: DkBlendFactor,
    ) {
        self.set_srcColorBlendFactor(src_color);
        self.set_dstColorBlendFactor(dst_color);
        self.set_srcAlphaBlendFactor(src_alpha);
        self.set_dstAlphaBlendFactor(dst_alpha);
    }
}

impl Default for DkBlendState {
    fn default() -> Self {
        let mut s = Self { bits: 0 };
        s.set_colorBlendOp(DkBlendOp::DkBlendOp_Add);
        s.set_srcColorBlendFactor(DkBlendFactor::DkBlendFactor_SrcAlpha);
        s.set_dstColorBlendFactor(DkBlendFactor::DkBlendFactor_InvSrcAlpha);
        s.set_alphaBlendOp(DkBlendOp::DkBlendOp_Add);
        s.set_srcAlphaBlendFactor(DkBlendFactor::DkBlendFactor_One);
        s.set_dstAlphaBlendFactor(DkBlendFactor::DkBlendFactor_Zero);
        s
    }
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkDepthStencilState {
    pub lo: u32,
    pub hi: u32,
}

impl DkDepthStencilState {
    fn set_bits(&mut self, offset: u32, width: u32, val: u32) {
        let mask = ((1u64 << width) - 1) << offset;
        let full = ((self.hi as u64) << 32) | (self.lo as u64);
        let next = (full & !mask) | ((val as u64) << offset);
        self.lo = next as u32;
        self.hi = (next >> 32) as u32;
    }
    #[inline]
    pub fn set_depthTestEnable(&mut self, val: u32) {
        self.set_bits(0, 1, val);
    }
    #[inline]
    pub fn set_depthWriteEnable(&mut self, val: u32) {
        self.set_bits(1, 1, val);
    }
    #[inline]
    pub fn set_stencilTestEnable(&mut self, val: u32) {
        self.set_bits(2, 1, val);
    }
    #[inline]
    pub fn set_depthCompareOp(&mut self, val: DkCompareOp) {
        self.set_bits(4, 4, val as u32);
    }
    #[inline]
    pub fn set_stencilFrontFailOp(&mut self, val: DkStencilOp) {
        self.set_bits(32, 4, val as u32);
    }
    #[inline]
    pub fn set_stencilFrontPassOp(&mut self, val: DkStencilOp) {
        self.set_bits(36, 4, val as u32);
    }
    #[inline]
    pub fn set_stencilFrontDepthFailOp(&mut self, val: DkStencilOp) {
        self.set_bits(40, 4, val as u32);
    }
    #[inline]
    pub fn set_stencilFrontCompareOp(&mut self, val: DkCompareOp) {
        self.set_bits(44, 4, val as u32);
    }
    #[inline]
    pub fn set_stencilBackFailOp(&mut self, val: DkStencilOp) {
        self.set_bits(48, 4, val as u32);
    }
    #[inline]
    pub fn set_stencilBackPassOp(&mut self, val: DkStencilOp) {
        self.set_bits(52, 4, val as u32);
    }
    #[inline]
    pub fn set_stencilBackDepthFailOp(&mut self, val: DkStencilOp) {
        self.set_bits(56, 4, val as u32);
    }
    #[inline]
    pub fn set_stencilBackCompareOp(&mut self, val: DkCompareOp) {
        self.set_bits(60, 4, val as u32);
    }
}

impl Default for DkDepthStencilState {
    fn default() -> Self {
        let mut s = Self { lo: 0, hi: 0 };
        s.set_depthTestEnable(1);
        s.set_depthWriteEnable(1);
        s.set_stencilTestEnable(0);
        s.set_depthCompareOp(DkCompareOp::DkCompareOp_Less);
        s.set_stencilFrontFailOp(DkStencilOp::DkStencilOp_Keep);
        s.set_stencilFrontPassOp(DkStencilOp::DkStencilOp_Replace);
        s.set_stencilFrontDepthFailOp(DkStencilOp::DkStencilOp_Keep);
        s.set_stencilFrontCompareOp(DkCompareOp::DkCompareOp_Always);
        s.set_stencilBackFailOp(DkStencilOp::DkStencilOp_Keep);
        s.set_stencilBackPassOp(DkStencilOp::DkStencilOp_Replace);
        s.set_stencilBackDepthFailOp(DkStencilOp::DkStencilOp_Keep);
        s.set_stencilBackCompareOp(DkCompareOp::DkCompareOp_Always);
        s
    }
}

#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
pub struct DkVtxAttribState {
    pub bits: u32,
}

impl DkVtxAttribState {
    fn set_bits(&mut self, offset: u32, width: u32, val: u32) {
        let mask = ((1u32 << width) - 1) << offset;
        self.bits = (self.bits & !mask) | ((val << offset) & mask);
    }
    #[inline]
    pub fn set_bufferId(&mut self, val: u32) {
        self.set_bits(0, 5, val);
    }
    #[inline]
    pub fn set_isFixed(&mut self, val: u32) {
        self.set_bits(6, 1, val);
    }
    #[inline]
    pub fn set_offset(&mut self, val: u32) {
        self.set_bits(7, 14, val);
    }
    #[inline]
    pub fn set_size(&mut self, val: DkVtxAttribSize) {
        self.set_bits(21, 6, val as u32);
    }
    #[inline]
    pub fn set_type(&mut self, val: DkVtxAttribType) {
        self.set_bits(27, 3, val as u32);
    }
    #[inline]
    pub fn set_isBgra(&mut self, val: u32) {
        self.set_bits(31, 1, val);
    }
    #[inline]
    pub fn offset(&self) -> u32 {
        (self.bits >> 7) & 16383
    }
    #[inline]
    pub fn size(&self) -> DkVtxAttribSize {
        match (self.bits >> 21) & 63 {
            18 => DkVtxAttribSize::DkVtxAttribSize_1x32,
            4 => DkVtxAttribSize::DkVtxAttribSize_2x32,
            2 => DkVtxAttribSize::DkVtxAttribSize_3x32,
            1 => DkVtxAttribSize::DkVtxAttribSize_4x32,
            27 => DkVtxAttribSize::DkVtxAttribSize_1x16,
            15 => DkVtxAttribSize::DkVtxAttribSize_2x16,
            5 => DkVtxAttribSize::DkVtxAttribSize_3x16,
            3 => DkVtxAttribSize::DkVtxAttribSize_4x16,
            29 => DkVtxAttribSize::DkVtxAttribSize_1x8,
            24 => DkVtxAttribSize::DkVtxAttribSize_2x8,
            19 => DkVtxAttribSize::DkVtxAttribSize_3x8,
            10 => DkVtxAttribSize::DkVtxAttribSize_4x8,
            48 => DkVtxAttribSize::DkVtxAttribSize_10_10_10_2,
            49 => DkVtxAttribSize::DkVtxAttribSize_11_11_10,
            _ => DkVtxAttribSize::DkVtxAttribSize_1x32,
        }
    }
}
