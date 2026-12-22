#![allow(
    clippy::enum_variant_names,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkResult {
    DkResult_Success = 0,
    DkResult_Fail = 1,
    DkResult_Timeout = 2,
    DkResult_OutOfMemory = 3,
    DkResult_NotImplemented = 4,
    DkResult_MisalignedSize = 5,
    DkResult_MisalignedData = 6,
    DkResult_BadInput = 7,
    DkResult_BadFlags = 8,
    DkResult_BadState = 9,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkStage {
    DkStage_Vertex = 0,
    DkStage_TessCtrl = 1,
    DkStage_TessEval = 2,
    DkStage_Geometry = 3,
    DkStage_Fragment = 4,
    DkStage_Compute = 5,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkBarrier {
    DkBarrier_None = 0,
    DkBarrier_Tiles = 1,
    DkBarrier_Fragments = 2,
    DkBarrier_Primitives = 3,
    DkBarrier_Full = 4,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkImageType {
    DkImageType_None = 0,
    DkImageType_1D = 1,
    DkImageType_2D = 2,
    DkImageType_3D = 3,
    DkImageType_1DArray = 4,
    DkImageType_2DArray = 5,
    DkImageType_2DMS = 6,
    DkImageType_2DMSArray = 7,
    DkImageType_Rectangle = 8,
    DkImageType_Cubemap = 9,
    DkImageType_CubemapArray = 10,
    DkImageType_Buffer = 11,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkImageFormat {
    DkImageFormat_None = 0,
    DkImageFormat_R8_Unorm = 1,
    DkImageFormat_R8_Snorm = 2,
    DkImageFormat_R8_Uint = 3,
    DkImageFormat_R8_Sint = 4,
    DkImageFormat_R16_Float = 5,
    DkImageFormat_R16_Unorm = 6,
    DkImageFormat_R16_Snorm = 7,
    DkImageFormat_R16_Uint = 8,
    DkImageFormat_R16_Sint = 9,
    DkImageFormat_R32_Float = 10,
    DkImageFormat_R32_Uint = 11,
    DkImageFormat_R32_Sint = 12,
    DkImageFormat_RG8_Unorm = 13,
    DkImageFormat_RG8_Snorm = 14,
    DkImageFormat_RG8_Uint = 15,
    DkImageFormat_RG8_Sint = 16,
    DkImageFormat_RG16_Float = 17,
    DkImageFormat_RG16_Unorm = 18,
    DkImageFormat_RG16_Snorm = 19,
    DkImageFormat_RG16_Uint = 20,
    DkImageFormat_RG16_Sint = 21,
    DkImageFormat_RG32_Float = 22,
    DkImageFormat_RG32_Uint = 23,
    DkImageFormat_RG32_Sint = 24,
    DkImageFormat_RGB32_Float = 25,
    DkImageFormat_RGB32_Uint = 26,
    DkImageFormat_RGB32_Sint = 27,
    DkImageFormat_RGBA8_Unorm = 28,
    DkImageFormat_RGBA8_Snorm = 29,
    DkImageFormat_RGBA8_Uint = 30,
    DkImageFormat_RGBA8_Sint = 31,
    DkImageFormat_RGBA16_Float = 32,
    DkImageFormat_RGBA16_Unorm = 33,
    DkImageFormat_RGBA16_Snorm = 34,
    DkImageFormat_RGBA16_Uint = 35,
    DkImageFormat_RGBA16_Sint = 36,
    DkImageFormat_RGBA32_Float = 37,
    DkImageFormat_RGBA32_Uint = 38,
    DkImageFormat_RGBA32_Sint = 39,
    DkImageFormat_S8 = 40,
    DkImageFormat_Z16 = 41,
    DkImageFormat_Z24X8 = 42,
    DkImageFormat_ZF32 = 43,
    DkImageFormat_Z24S8 = 44,
    DkImageFormat_ZF32_X24S8 = 45,
    DkImageFormat_RGBX8_Unorm_sRGB = 46,
    DkImageFormat_RGBA8_Unorm_sRGB = 47,
    DkImageFormat_RGBA4_Unorm = 48,
    DkImageFormat_RGB5_Unorm = 49,
    DkImageFormat_RGB5A1_Unorm = 50,
    DkImageFormat_RGB565_Unorm = 51,
    DkImageFormat_RGB10A2_Unorm = 52,
    DkImageFormat_RGB10A2_Uint = 53,
    DkImageFormat_RG11B10_Float = 54,
    DkImageFormat_E5BGR9_Float = 55,
    DkImageFormat_RGB_BC1 = 56,
    DkImageFormat_RGBA_BC1 = 57,
    DkImageFormat_RGBA_BC2 = 58,
    DkImageFormat_RGBA_BC3 = 59,
    DkImageFormat_RGB_BC1_sRGB = 60,
    DkImageFormat_RGBA_BC1_sRGB = 61,
    DkImageFormat_RGBA_BC2_sRGB = 62,
    DkImageFormat_RGBA_BC3_sRGB = 63,
    DkImageFormat_R_BC4_Unorm = 64,
    DkImageFormat_R_BC4_Snorm = 65,
    DkImageFormat_RG_BC5_Unorm = 66,
    DkImageFormat_RG_BC5_Snorm = 67,
    DkImageFormat_RGBA_BC7_Unorm = 68,
    DkImageFormat_RGBA_BC7_Unorm_sRGB = 69,
    DkImageFormat_RGBA_BC6H_SF16_Float = 70,
    DkImageFormat_RGBA_BC6H_UF16_Float = 71,
    DkImageFormat_RGBX8_Unorm = 72,
    DkImageFormat_RGBX8_Snorm = 73,
    DkImageFormat_RGBX8_Uint = 74,
    DkImageFormat_RGBX8_Sint = 75,
    DkImageFormat_RGBX16_Float = 76,
    DkImageFormat_RGBX16_Unorm = 77,
    DkImageFormat_RGBX16_Snorm = 78,
    DkImageFormat_RGBX16_Uint = 79,
    DkImageFormat_RGBX16_Sint = 80,
    DkImageFormat_RGBX32_Float = 81,
    DkImageFormat_RGBX32_Uint = 82,
    DkImageFormat_RGBX32_Sint = 83,
    DkImageFormat_RGBA_ASTC_4x4 = 84,
    DkImageFormat_RGBA_ASTC_5x4 = 85,
    DkImageFormat_RGBA_ASTC_5x5 = 86,
    DkImageFormat_RGBA_ASTC_6x5 = 87,
    DkImageFormat_RGBA_ASTC_6x6 = 88,
    DkImageFormat_RGBA_ASTC_8x5 = 89,
    DkImageFormat_RGBA_ASTC_8x6 = 90,
    DkImageFormat_RGBA_ASTC_8x8 = 91,
    DkImageFormat_RGBA_ASTC_10x5 = 92,
    DkImageFormat_RGBA_ASTC_10x6 = 93,
    DkImageFormat_RGBA_ASTC_10x8 = 94,
    DkImageFormat_RGBA_ASTC_10x10 = 95,
    DkImageFormat_RGBA_ASTC_12x10 = 96,
    DkImageFormat_RGBA_ASTC_12x12 = 97,
    DkImageFormat_RGBA_ASTC_4x4_sRGB = 98,
    DkImageFormat_RGBA_ASTC_5x4_sRGB = 99,
    DkImageFormat_RGBA_ASTC_5x5_sRGB = 100,
    DkImageFormat_RGBA_ASTC_6x5_sRGB = 101,
    DkImageFormat_RGBA_ASTC_6x6_sRGB = 102,
    DkImageFormat_RGBA_ASTC_8x5_sRGB = 103,
    DkImageFormat_RGBA_ASTC_8x6_sRGB = 104,
    DkImageFormat_RGBA_ASTC_8x8_sRGB = 105,
    DkImageFormat_RGBA_ASTC_10x5_sRGB = 106,
    DkImageFormat_RGBA_ASTC_10x6_sRGB = 107,
    DkImageFormat_RGBA_ASTC_10x8_sRGB = 108,
    DkImageFormat_RGBA_ASTC_10x10_sRGB = 109,
    DkImageFormat_RGBA_ASTC_12x10_sRGB = 110,
    DkImageFormat_RGBA_ASTC_12x12_sRGB = 111,
    DkImageFormat_BGR565_Unorm = 112,
    DkImageFormat_BGR5_Unorm = 113,
    DkImageFormat_BGR5A1_Unorm = 114,
    DkImageFormat_A5BGR5_Unorm = 115,
    DkImageFormat_BGRX8_Unorm = 116,
    DkImageFormat_BGRA8_Unorm = 117,
    DkImageFormat_BGRX8_Unorm_sRGB = 118,
    DkImageFormat_BGRA8_Unorm_sRGB = 119,
    DkImageFormat_R_ETC2_Unorm = 120,
    DkImageFormat_R_ETC2_Snorm = 121,
    DkImageFormat_RG_ETC2_Unorm = 122,
    DkImageFormat_RG_ETC2_Snorm = 123,
    DkImageFormat_RGB_ETC2 = 124,
    DkImageFormat_RGB_PTA_ETC2 = 125,
    DkImageFormat_RGBA_ETC2 = 126,
    DkImageFormat_RGB_ETC2_sRGB = 127,
    DkImageFormat_RGB_PTA_ETC2_sRGB = 128,
    DkImageFormat_RGBA_ETC2_sRGB = 129,
    DkImageFormat_Count = 130,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkImageSwizzle {
    DkImageSwizzle_Zero = 0,
    DkImageSwizzle_One = 1,
    DkImageSwizzle_Red = 2,
    DkImageSwizzle_Green = 3,
    DkImageSwizzle_Blue = 4,
    DkImageSwizzle_Alpha = 5,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkMsMode {
    DkMsMode_1x = 0,
    DkMsMode_2x = 1,
    DkMsMode_4x = 2,
    DkMsMode_8x = 3,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkDsSource {
    DkDsSource_Depth = 0,
    DkDsSource_Stencil = 1,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkTileSize {
    DkTileSize_OneGob = 0,
    DkTileSize_TwoGobs = 1,
    DkTileSize_FourGobs = 2,
    DkTileSize_EightGobs = 3,
    DkTileSize_SixteenGobs = 4,
    DkTileSize_ThirtyTwoGobs = 5,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkFilter {
    DkFilter_Nearest = 1,
    DkFilter_Linear = 2,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkMipFilter {
    DkMipFilter_None = 1,
    DkMipFilter_Nearest = 2,
    DkMipFilter_Linear = 3,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkWrapMode {
    DkWrapMode_Repeat = 0,
    DkWrapMode_MirroredRepeat = 1,
    DkWrapMode_ClampToEdge = 2,
    DkWrapMode_ClampToBorder = 3,
    DkWrapMode_Clamp = 4,
    DkWrapMode_MirrorClampToEdge = 5,
    DkWrapMode_MirrorClampToBorder = 6,
    DkWrapMode_MirrorClamp = 7,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkCompareOp {
    DkCompareOp_Never = 1,
    DkCompareOp_Less = 2,
    DkCompareOp_Equal = 3,
    DkCompareOp_Lequal = 4,
    DkCompareOp_Greater = 5,
    DkCompareOp_NotEqual = 6,
    DkCompareOp_Gequal = 7,
    DkCompareOp_Always = 8,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkSamplerReduction {
    DkSamplerReduction_WeightedAverage = 0,
    DkSamplerReduction_Min = 1,
    DkSamplerReduction_Max = 2,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkPolygonMode {
    DkPolygonMode_Point = 0,
    DkPolygonMode_Line = 1,
    DkPolygonMode_Fill = 2,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkFace {
    DkFace_None = 0,
    DkFace_Front = 1,
    DkFace_Back = 2,
    DkFace_FrontAndBack = 3,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkFrontFace {
    DkFrontFace_CW = 0,
    DkFrontFace_CCW = 1,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkProvokingVertex {
    DkProvokingVertex_First = 0,
    DkProvokingVertex_Last = 1,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkCoverageModulation {
    DkCoverageModulation_None = 0,
    DkCoverageModulation_Rgb = 1,
    DkCoverageModulation_Alpha = 2,
    DkCoverageModulation_Rgba = 3,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkLogicOp {
    DkLogicOp_Clear = 0,
    DkLogicOp_And = 1,
    DkLogicOp_AndReverse = 2,
    DkLogicOp_Copy = 3,
    DkLogicOp_AndInverted = 4,
    DkLogicOp_NoOp = 5,
    DkLogicOp_Xor = 6,
    DkLogicOp_Or = 7,
    DkLogicOp_Nor = 8,
    DkLogicOp_Equivalent = 9,
    DkLogicOp_Invert = 10,
    DkLogicOp_OrReverse = 11,
    DkLogicOp_CopyInverted = 12,
    DkLogicOp_OrInverted = 13,
    DkLogicOp_Nand = 14,
    DkLogicOp_Set = 15,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkBlendOp {
    DkBlendOp_Add = 1,
    DkBlendOp_Sub = 2,
    DkBlendOp_RevSub = 3,
    DkBlendOp_Min = 4,
    DkBlendOp_Max = 5,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkBlendFactor {
    DkBlendFactor_Zero = 1,
    DkBlendFactor_One = 2,
    DkBlendFactor_SrcColor = 3,
    DkBlendFactor_InvSrcColor = 4,
    DkBlendFactor_SrcAlpha = 5,
    DkBlendFactor_InvSrcAlpha = 6,
    DkBlendFactor_DstAlpha = 7,
    DkBlendFactor_InvDstAlpha = 8,
    DkBlendFactor_DstColor = 9,
    DkBlendFactor_InvDstColor = 10,
    DkBlendFactor_SrcAlphaSaturate = 11,
    DkBlendFactor_Src1Color = 16,
    DkBlendFactor_InvSrc1Color = 17,
    DkBlendFactor_Src1Alpha = 18,
    DkBlendFactor_InvSrc1Alpha = 19,
    DkBlendFactor_ConstColor = 33,
    DkBlendFactor_InvConstColor = 34,
    DkBlendFactor_ConstAlpha = 35,
    DkBlendFactor_InvConstAlpha = 36,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkStencilOp {
    DkStencilOp_Keep = 1,
    DkStencilOp_Zero = 2,
    DkStencilOp_Replace = 3,
    DkStencilOp_Incr = 4,
    DkStencilOp_Decr = 5,
    DkStencilOp_Invert = 6,
    DkStencilOp_IncrWrap = 7,
    DkStencilOp_DecrWrap = 8,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkVtxAttribSize {
    DkVtxAttribSize_1x32 = 18,
    DkVtxAttribSize_2x32 = 4,
    DkVtxAttribSize_3x32 = 2,
    DkVtxAttribSize_4x32 = 1,
    DkVtxAttribSize_1x16 = 27,
    DkVtxAttribSize_2x16 = 15,
    DkVtxAttribSize_3x16 = 5,
    DkVtxAttribSize_4x16 = 3,
    DkVtxAttribSize_1x8 = 29,
    DkVtxAttribSize_2x8 = 24,
    DkVtxAttribSize_3x8 = 19,
    DkVtxAttribSize_4x8 = 10,
    DkVtxAttribSize_10_10_10_2 = 48,
    DkVtxAttribSize_11_11_10 = 49,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkVtxAttribType {
    DkVtxAttribType_None = 0,
    DkVtxAttribType_Snorm = 1,
    DkVtxAttribType_Unorm = 2,
    DkVtxAttribType_Sint = 3,
    DkVtxAttribType_Uint = 4,
    DkVtxAttribType_Uscaled = 5,
    DkVtxAttribType_Sscaled = 6,
    DkVtxAttribType_Float = 7,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkPrimitive {
    DkPrimitive_Points = 0,
    DkPrimitive_Lines = 1,
    DkPrimitive_LineLoop = 2,
    DkPrimitive_LineStrip = 3,
    DkPrimitive_Triangles = 4,
    DkPrimitive_TriangleStrip = 5,
    DkPrimitive_TriangleFan = 6,
    DkPrimitive_Quads = 7,
    DkPrimitive_QuadStrip = 8,
    DkPrimitive_Polygon = 9,
    DkPrimitive_LinesAdjacency = 10,
    DkPrimitive_LineStripAdjacency = 11,
    DkPrimitive_TrianglesAdjacency = 12,
    DkPrimitive_TriangleStripAdjacency = 13,
    DkPrimitive_Patches = 14,
}

#[repr(u32)]
#[non_exhaustive]
#[derive(Debug, Copy, Clone, PartialEq, Eq, Hash)]
pub enum DkIdxFormat {
    DkIdxFormat_Uint8 = 0,
    DkIdxFormat_Uint16 = 1,
    DkIdxFormat_Uint32 = 2,
}
