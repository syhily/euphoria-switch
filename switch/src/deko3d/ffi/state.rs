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
    #[inline]
    pub fn rasterizerEnable(&self) -> u32 {
        self.bits & 1
    }
    #[inline]
    pub fn depthClampEnable(&self) -> u32 {
        (self.bits >> 1) & 1
    }
    #[inline]
    pub fn fillRectangleEnable(&self) -> u32 {
        (self.bits >> 2) & 1
    }
    #[inline]
    pub fn polygonModeFront(&self) -> DkPolygonMode {
        match (self.bits >> 3) & 3 {
            0 => DkPolygonMode::DkPolygonMode_Point,
            1 => DkPolygonMode::DkPolygonMode_Line,
            2 => DkPolygonMode::DkPolygonMode_Fill,
            _ => DkPolygonMode::DkPolygonMode_Point,
        }
    }
    #[inline]
    pub fn polygonModeBack(&self) -> DkPolygonMode {
        match (self.bits >> 5) & 3 {
            0 => DkPolygonMode::DkPolygonMode_Point,
            1 => DkPolygonMode::DkPolygonMode_Line,
            2 => DkPolygonMode::DkPolygonMode_Fill,
            _ => DkPolygonMode::DkPolygonMode_Point,
        }
    }
    #[inline]
    pub fn cullMode(&self) -> DkFace {
        match (self.bits >> 7) & 3 {
            0 => DkFace::DkFace_None,
            1 => DkFace::DkFace_Front,
            2 => DkFace::DkFace_Back,
            3 => DkFace::DkFace_FrontAndBack,
            _ => DkFace::DkFace_None,
        }
    }
    #[inline]
    pub fn frontFace(&self) -> DkFrontFace {
        match (self.bits >> 9) & 1 {
            0 => DkFrontFace::DkFrontFace_CW,
            1 => DkFrontFace::DkFrontFace_CCW,
            _ => DkFrontFace::DkFrontFace_CW,
        }
    }
    #[inline]
    pub fn provokingVertex(&self) -> DkProvokingVertex {
        match (self.bits >> 10) & 1 {
            0 => DkProvokingVertex::DkProvokingVertex_First,
            1 => DkProvokingVertex::DkProvokingVertex_Last,
            _ => DkProvokingVertex::DkProvokingVertex_First,
        }
    }
    #[inline]
    pub fn polygonSmoothEnableMask(&self) -> u32 {
        (self.bits >> 11) & 7
    }
    #[inline]
    pub fn depthBiasEnableMask(&self) -> u32 {
        (self.bits >> 14) & 7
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
    #[inline]
    pub fn mode(&self) -> DkMsMode {
        match self.bits & 7 {
            0 => DkMsMode::DkMsMode_1x,
            1 => DkMsMode::DkMsMode_2x,
            2 => DkMsMode::DkMsMode_4x,
            3 => DkMsMode::DkMsMode_8x,
            _ => DkMsMode::DkMsMode_1x,
        }
    }
    #[inline]
    pub fn rasterizerMode(&self) -> DkMsMode {
        match (self.bits >> 3) & 7 {
            0 => DkMsMode::DkMsMode_1x,
            1 => DkMsMode::DkMsMode_2x,
            2 => DkMsMode::DkMsMode_4x,
            3 => DkMsMode::DkMsMode_8x,
            _ => DkMsMode::DkMsMode_1x,
        }
    }
    #[inline]
    pub fn alphaToCoverageEnable(&self) -> u32 {
        (self.bits >> 6) & 1
    }
    #[inline]
    pub fn alphaToCoverageDither(&self) -> u32 {
        (self.bits >> 7) & 1
    }
    #[inline]
    pub fn coverageToColorEnable(&self) -> u32 {
        (self.bits >> 8) & 1
    }
    #[inline]
    pub fn coverageToColorOutput(&self) -> u32 {
        (self.bits >> 9) & 7
    }
    #[inline]
    pub fn coverageModulation(&self) -> DkCoverageModulation {
        match (self.bits >> 12) & 3 {
            0 => DkCoverageModulation::DkCoverageModulation_None,
            1 => DkCoverageModulation::DkCoverageModulation_Rgb,
            2 => DkCoverageModulation::DkCoverageModulation_Alpha,
            3 => DkCoverageModulation::DkCoverageModulation_Rgba,
            _ => DkCoverageModulation::DkCoverageModulation_None,
        }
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
    #[inline]
    pub fn logicOp(&self) -> DkLogicOp {
        match (self.bits >> 8) & 255 {
            0 => DkLogicOp::DkLogicOp_Clear,
            1 => DkLogicOp::DkLogicOp_And,
            2 => DkLogicOp::DkLogicOp_AndReverse,
            3 => DkLogicOp::DkLogicOp_Copy,
            4 => DkLogicOp::DkLogicOp_AndInverted,
            5 => DkLogicOp::DkLogicOp_NoOp,
            6 => DkLogicOp::DkLogicOp_Xor,
            7 => DkLogicOp::DkLogicOp_Or,
            8 => DkLogicOp::DkLogicOp_Nor,
            9 => DkLogicOp::DkLogicOp_Equivalent,
            10 => DkLogicOp::DkLogicOp_Invert,
            11 => DkLogicOp::DkLogicOp_OrReverse,
            12 => DkLogicOp::DkLogicOp_CopyInverted,
            13 => DkLogicOp::DkLogicOp_OrInverted,
            14 => DkLogicOp::DkLogicOp_Nand,
            15 => DkLogicOp::DkLogicOp_Set,
            _ => DkLogicOp::DkLogicOp_Clear,
        }
    }
    #[inline]
    pub fn alphaCompareOp(&self) -> DkCompareOp {
        match (self.bits >> 16) & 15 {
            1 => DkCompareOp::DkCompareOp_Never,
            2 => DkCompareOp::DkCompareOp_Less,
            3 => DkCompareOp::DkCompareOp_Equal,
            4 => DkCompareOp::DkCompareOp_Lequal,
            5 => DkCompareOp::DkCompareOp_Greater,
            6 => DkCompareOp::DkCompareOp_NotEqual,
            7 => DkCompareOp::DkCompareOp_Gequal,
            8 => DkCompareOp::DkCompareOp_Always,
            _ => DkCompareOp::DkCompareOp_Never,
        }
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
    #[inline]
    pub fn colorBlendOp(&self) -> DkBlendOp {
        match self.bits & 7 {
            1 => DkBlendOp::DkBlendOp_Add,
            2 => DkBlendOp::DkBlendOp_Sub,
            3 => DkBlendOp::DkBlendOp_RevSub,
            4 => DkBlendOp::DkBlendOp_Min,
            5 => DkBlendOp::DkBlendOp_Max,
            _ => DkBlendOp::DkBlendOp_Add,
        }
    }
    #[inline]
    pub fn srcColorBlendFactor(&self) -> DkBlendFactor {
        match (self.bits >> 3) & 63 {
            1 => DkBlendFactor::DkBlendFactor_Zero,
            2 => DkBlendFactor::DkBlendFactor_One,
            3 => DkBlendFactor::DkBlendFactor_SrcColor,
            4 => DkBlendFactor::DkBlendFactor_InvSrcColor,
            5 => DkBlendFactor::DkBlendFactor_SrcAlpha,
            6 => DkBlendFactor::DkBlendFactor_InvSrcAlpha,
            7 => DkBlendFactor::DkBlendFactor_DstAlpha,
            8 => DkBlendFactor::DkBlendFactor_InvDstAlpha,
            9 => DkBlendFactor::DkBlendFactor_DstColor,
            10 => DkBlendFactor::DkBlendFactor_InvDstColor,
            11 => DkBlendFactor::DkBlendFactor_SrcAlphaSaturate,
            16 => DkBlendFactor::DkBlendFactor_Src1Color,
            17 => DkBlendFactor::DkBlendFactor_InvSrc1Color,
            18 => DkBlendFactor::DkBlendFactor_Src1Alpha,
            19 => DkBlendFactor::DkBlendFactor_InvSrc1Alpha,
            33 => DkBlendFactor::DkBlendFactor_ConstColor,
            34 => DkBlendFactor::DkBlendFactor_InvConstColor,
            35 => DkBlendFactor::DkBlendFactor_ConstAlpha,
            36 => DkBlendFactor::DkBlendFactor_InvConstAlpha,
            _ => DkBlendFactor::DkBlendFactor_Zero,
        }
    }
    #[inline]
    pub fn dstColorBlendFactor(&self) -> DkBlendFactor {
        match (self.bits >> 9) & 63 {
            1 => DkBlendFactor::DkBlendFactor_Zero,
            2 => DkBlendFactor::DkBlendFactor_One,
            3 => DkBlendFactor::DkBlendFactor_SrcColor,
            4 => DkBlendFactor::DkBlendFactor_InvSrcColor,
            5 => DkBlendFactor::DkBlendFactor_SrcAlpha,
            6 => DkBlendFactor::DkBlendFactor_InvSrcAlpha,
            7 => DkBlendFactor::DkBlendFactor_DstAlpha,
            8 => DkBlendFactor::DkBlendFactor_InvDstAlpha,
            9 => DkBlendFactor::DkBlendFactor_DstColor,
            10 => DkBlendFactor::DkBlendFactor_InvDstColor,
            11 => DkBlendFactor::DkBlendFactor_SrcAlphaSaturate,
            16 => DkBlendFactor::DkBlendFactor_Src1Color,
            17 => DkBlendFactor::DkBlendFactor_InvSrc1Color,
            18 => DkBlendFactor::DkBlendFactor_Src1Alpha,
            19 => DkBlendFactor::DkBlendFactor_InvSrc1Alpha,
            33 => DkBlendFactor::DkBlendFactor_ConstColor,
            34 => DkBlendFactor::DkBlendFactor_InvConstColor,
            35 => DkBlendFactor::DkBlendFactor_ConstAlpha,
            36 => DkBlendFactor::DkBlendFactor_InvConstAlpha,
            _ => DkBlendFactor::DkBlendFactor_Zero,
        }
    }
    #[inline]
    pub fn alphaBlendOp(&self) -> DkBlendOp {
        match (self.bits >> 15) & 7 {
            1 => DkBlendOp::DkBlendOp_Add,
            2 => DkBlendOp::DkBlendOp_Sub,
            3 => DkBlendOp::DkBlendOp_RevSub,
            4 => DkBlendOp::DkBlendOp_Min,
            5 => DkBlendOp::DkBlendOp_Max,
            _ => DkBlendOp::DkBlendOp_Add,
        }
    }
    #[inline]
    pub fn srcAlphaBlendFactor(&self) -> DkBlendFactor {
        match (self.bits >> 18) & 63 {
            1 => DkBlendFactor::DkBlendFactor_Zero,
            2 => DkBlendFactor::DkBlendFactor_One,
            3 => DkBlendFactor::DkBlendFactor_SrcColor,
            4 => DkBlendFactor::DkBlendFactor_InvSrcColor,
            5 => DkBlendFactor::DkBlendFactor_SrcAlpha,
            6 => DkBlendFactor::DkBlendFactor_InvSrcAlpha,
            7 => DkBlendFactor::DkBlendFactor_DstAlpha,
            8 => DkBlendFactor::DkBlendFactor_InvDstAlpha,
            9 => DkBlendFactor::DkBlendFactor_DstColor,
            10 => DkBlendFactor::DkBlendFactor_InvDstColor,
            11 => DkBlendFactor::DkBlendFactor_SrcAlphaSaturate,
            16 => DkBlendFactor::DkBlendFactor_Src1Color,
            17 => DkBlendFactor::DkBlendFactor_InvSrc1Color,
            18 => DkBlendFactor::DkBlendFactor_Src1Alpha,
            19 => DkBlendFactor::DkBlendFactor_InvSrc1Alpha,
            33 => DkBlendFactor::DkBlendFactor_ConstColor,
            34 => DkBlendFactor::DkBlendFactor_InvConstColor,
            35 => DkBlendFactor::DkBlendFactor_ConstAlpha,
            36 => DkBlendFactor::DkBlendFactor_InvConstAlpha,
            _ => DkBlendFactor::DkBlendFactor_Zero,
        }
    }
    #[inline]
    pub fn dstAlphaBlendFactor(&self) -> DkBlendFactor {
        match (self.bits >> 24) & 63 {
            1 => DkBlendFactor::DkBlendFactor_Zero,
            2 => DkBlendFactor::DkBlendFactor_One,
            3 => DkBlendFactor::DkBlendFactor_SrcColor,
            4 => DkBlendFactor::DkBlendFactor_InvSrcColor,
            5 => DkBlendFactor::DkBlendFactor_SrcAlpha,
            6 => DkBlendFactor::DkBlendFactor_InvSrcAlpha,
            7 => DkBlendFactor::DkBlendFactor_DstAlpha,
            8 => DkBlendFactor::DkBlendFactor_InvDstAlpha,
            9 => DkBlendFactor::DkBlendFactor_DstColor,
            10 => DkBlendFactor::DkBlendFactor_InvDstColor,
            11 => DkBlendFactor::DkBlendFactor_SrcAlphaSaturate,
            16 => DkBlendFactor::DkBlendFactor_Src1Color,
            17 => DkBlendFactor::DkBlendFactor_InvSrc1Color,
            18 => DkBlendFactor::DkBlendFactor_Src1Alpha,
            19 => DkBlendFactor::DkBlendFactor_InvSrc1Alpha,
            33 => DkBlendFactor::DkBlendFactor_ConstColor,
            34 => DkBlendFactor::DkBlendFactor_InvConstColor,
            35 => DkBlendFactor::DkBlendFactor_ConstAlpha,
            36 => DkBlendFactor::DkBlendFactor_InvConstAlpha,
            _ => DkBlendFactor::DkBlendFactor_Zero,
        }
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
    #[inline]
    pub fn depthTestEnable(&self) -> u32 {
        self.lo & 1
    }
    #[inline]
    pub fn depthWriteEnable(&self) -> u32 {
        (self.lo >> 1) & 1
    }
    #[inline]
    pub fn stencilTestEnable(&self) -> u32 {
        (self.lo >> 2) & 1
    }
    #[inline]
    pub fn depthCompareOp(&self) -> DkCompareOp {
        match (self.lo >> 4) & 15 {
            1 => DkCompareOp::DkCompareOp_Never,
            2 => DkCompareOp::DkCompareOp_Less,
            3 => DkCompareOp::DkCompareOp_Equal,
            4 => DkCompareOp::DkCompareOp_Lequal,
            5 => DkCompareOp::DkCompareOp_Greater,
            6 => DkCompareOp::DkCompareOp_NotEqual,
            7 => DkCompareOp::DkCompareOp_Gequal,
            8 => DkCompareOp::DkCompareOp_Always,
            _ => DkCompareOp::DkCompareOp_Never,
        }
    }
    #[inline]
    pub fn stencilFrontFailOp(&self) -> DkStencilOp {
        match self.hi & 15 {
            1 => DkStencilOp::DkStencilOp_Keep,
            2 => DkStencilOp::DkStencilOp_Zero,
            3 => DkStencilOp::DkStencilOp_Replace,
            4 => DkStencilOp::DkStencilOp_Incr,
            5 => DkStencilOp::DkStencilOp_Decr,
            6 => DkStencilOp::DkStencilOp_Invert,
            7 => DkStencilOp::DkStencilOp_IncrWrap,
            8 => DkStencilOp::DkStencilOp_DecrWrap,
            _ => DkStencilOp::DkStencilOp_Keep,
        }
    }
    #[inline]
    pub fn stencilFrontPassOp(&self) -> DkStencilOp {
        match (self.hi >> 4) & 15 {
            1 => DkStencilOp::DkStencilOp_Keep,
            2 => DkStencilOp::DkStencilOp_Zero,
            3 => DkStencilOp::DkStencilOp_Replace,
            4 => DkStencilOp::DkStencilOp_Incr,
            5 => DkStencilOp::DkStencilOp_Decr,
            6 => DkStencilOp::DkStencilOp_Invert,
            7 => DkStencilOp::DkStencilOp_IncrWrap,
            8 => DkStencilOp::DkStencilOp_DecrWrap,
            _ => DkStencilOp::DkStencilOp_Keep,
        }
    }
    #[inline]
    pub fn stencilFrontDepthFailOp(&self) -> DkStencilOp {
        match (self.hi >> 8) & 15 {
            1 => DkStencilOp::DkStencilOp_Keep,
            2 => DkStencilOp::DkStencilOp_Zero,
            3 => DkStencilOp::DkStencilOp_Replace,
            4 => DkStencilOp::DkStencilOp_Incr,
            5 => DkStencilOp::DkStencilOp_Decr,
            6 => DkStencilOp::DkStencilOp_Invert,
            7 => DkStencilOp::DkStencilOp_IncrWrap,
            8 => DkStencilOp::DkStencilOp_DecrWrap,
            _ => DkStencilOp::DkStencilOp_Keep,
        }
    }
    #[inline]
    pub fn stencilFrontCompareOp(&self) -> DkCompareOp {
        match (self.hi >> 12) & 15 {
            1 => DkCompareOp::DkCompareOp_Never,
            2 => DkCompareOp::DkCompareOp_Less,
            3 => DkCompareOp::DkCompareOp_Equal,
            4 => DkCompareOp::DkCompareOp_Lequal,
            5 => DkCompareOp::DkCompareOp_Greater,
            6 => DkCompareOp::DkCompareOp_NotEqual,
            7 => DkCompareOp::DkCompareOp_Gequal,
            8 => DkCompareOp::DkCompareOp_Always,
            _ => DkCompareOp::DkCompareOp_Never,
        }
    }
    #[inline]
    pub fn stencilBackFailOp(&self) -> DkStencilOp {
        match (self.hi >> 16) & 15 {
            1 => DkStencilOp::DkStencilOp_Keep,
            2 => DkStencilOp::DkStencilOp_Zero,
            3 => DkStencilOp::DkStencilOp_Replace,
            4 => DkStencilOp::DkStencilOp_Incr,
            5 => DkStencilOp::DkStencilOp_Decr,
            6 => DkStencilOp::DkStencilOp_Invert,
            7 => DkStencilOp::DkStencilOp_IncrWrap,
            8 => DkStencilOp::DkStencilOp_DecrWrap,
            _ => DkStencilOp::DkStencilOp_Keep,
        }
    }
    #[inline]
    pub fn stencilBackPassOp(&self) -> DkStencilOp {
        match (self.hi >> 20) & 15 {
            1 => DkStencilOp::DkStencilOp_Keep,
            2 => DkStencilOp::DkStencilOp_Zero,
            3 => DkStencilOp::DkStencilOp_Replace,
            4 => DkStencilOp::DkStencilOp_Incr,
            5 => DkStencilOp::DkStencilOp_Decr,
            6 => DkStencilOp::DkStencilOp_Invert,
            7 => DkStencilOp::DkStencilOp_IncrWrap,
            8 => DkStencilOp::DkStencilOp_DecrWrap,
            _ => DkStencilOp::DkStencilOp_Keep,
        }
    }
    #[inline]
    pub fn stencilBackDepthFailOp(&self) -> DkStencilOp {
        match (self.hi >> 24) & 15 {
            1 => DkStencilOp::DkStencilOp_Keep,
            2 => DkStencilOp::DkStencilOp_Zero,
            3 => DkStencilOp::DkStencilOp_Replace,
            4 => DkStencilOp::DkStencilOp_Incr,
            5 => DkStencilOp::DkStencilOp_Decr,
            6 => DkStencilOp::DkStencilOp_Invert,
            7 => DkStencilOp::DkStencilOp_IncrWrap,
            8 => DkStencilOp::DkStencilOp_DecrWrap,
            _ => DkStencilOp::DkStencilOp_Keep,
        }
    }
    #[inline]
    pub fn stencilBackCompareOp(&self) -> DkCompareOp {
        match (self.hi >> 28) & 15 {
            1 => DkCompareOp::DkCompareOp_Never,
            2 => DkCompareOp::DkCompareOp_Less,
            3 => DkCompareOp::DkCompareOp_Equal,
            4 => DkCompareOp::DkCompareOp_Lequal,
            5 => DkCompareOp::DkCompareOp_Greater,
            6 => DkCompareOp::DkCompareOp_NotEqual,
            7 => DkCompareOp::DkCompareOp_Gequal,
            8 => DkCompareOp::DkCompareOp_Always,
            _ => DkCompareOp::DkCompareOp_Never,
        }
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
    pub fn bufferId(&self) -> u32 {
        self.bits & 31
    }
    #[inline]
    pub fn isFixed(&self) -> u32 {
        (self.bits >> 6) & 1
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
    #[inline]
    pub fn type_(&self) -> DkVtxAttribType {
        match (self.bits >> 27) & 7 {
            0 => DkVtxAttribType::DkVtxAttribType_None,
            1 => DkVtxAttribType::DkVtxAttribType_Snorm,
            2 => DkVtxAttribType::DkVtxAttribType_Unorm,
            3 => DkVtxAttribType::DkVtxAttribType_Sint,
            4 => DkVtxAttribType::DkVtxAttribType_Uint,
            5 => DkVtxAttribType::DkVtxAttribType_Uscaled,
            6 => DkVtxAttribType::DkVtxAttribType_Sscaled,
            7 => DkVtxAttribType::DkVtxAttribType_Float,
            _ => DkVtxAttribType::DkVtxAttribType_None,
        }
    }
    #[inline]
    pub fn isBgra(&self) -> u32 {
        (self.bits >> 31) & 1
    }
}
