#![allow(
    clippy::enum_variant_names,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]

use core::ffi::c_char;
use core::ffi::c_void;

pub type DkGpuAddr = u64;
pub type DkCmdList = usize;
pub type DkResHandle = u32;

#[inline]
pub const fn make_image_handle(id: u32) -> DkResHandle {
    id & ((1u32 << 20) - 1)
}

#[inline]
pub const fn make_texture_handle(image_id: u32, sampler_id: u32) -> DkResHandle {
    make_image_handle(image_id) | (sampler_id << 20)
}

pub enum DkDeviceHandle {}
pub type DkDevice = *mut DkDeviceHandle;

pub enum DkMemBlockHandle {}
pub type DkMemBlock = *mut DkMemBlockHandle;

pub enum DkCmdBufHandle {}
pub type DkCmdBuf = *mut DkCmdBufHandle;

pub enum DkQueueHandle {}
pub type DkQueue = *mut DkQueueHandle;

pub enum DkSwapchainHandle {}
pub type DkSwapchain = *mut DkSwapchainHandle;

pub const DK_MEMBLOCK_ALIGNMENT: u32 = 4096;
pub const DK_QUEUE_MIN_CMDMEM_SIZE: u32 = 65536;
pub const DK_PER_WARP_SCRATCH_MEM_ALIGNMENT: u32 = 512;
pub const DK_NUM_TEXTURE_BINDINGS: u32 = 32;
pub const DK_NUM_IMAGE_BINDINGS: u32 = 8;
pub const DK_UNIFORM_BUF_MAX_SIZE: u32 = 65536;
pub const DK_DEFAULT_MAX_COMPUTE_CONCURRENT_JOBS: u32 = 128;
pub const DK_SHADER_CODE_ALIGNMENT: u32 = 256;
pub const DK_SHADER_CODE_UNUSABLE_SIZE: u32 = 1024;
pub const DkDeviceFlags_DepthZeroToOne: u32 = 0;
pub const DkDeviceFlags_OriginUpperLeft: u32 = 0;
pub const DkMemBlockFlags_CpuCached: u32 = 2;
pub const DkMemBlockFlags_CpuUncached: u32 = 1;
pub const DkMemBlockFlags_GpuCached: u32 = 8;
pub const DkMemBlockFlags_Code: u32 = 16;
pub const DkMemBlockFlags_Image: u32 = 32;
pub const DkMemBlockFlags_ZeroFillInit: u32 = 256;
pub const DkQueueFlags_Compute: u32 = 2;
pub const DkQueueFlags_EnableZcull: u32 = 0;
pub const DkQueueFlags_Graphics: u32 = 1;
pub const DkQueueFlags_HighPrio: u32 = 4;
pub const DkQueueFlags_MediumPrio: u32 = 0;
pub const DkStageFlag_Compute: u32 = 32;
pub const DkStageFlag_GraphicsMask: u32 = 31;
pub const DkImageFlags_CustomTileSize: u32 = 2;
pub const DkImageFlags_HwCompression: u32 = 4;
pub const DkImageFlags_Usage2DEngine: u32 = 2048;
pub const DkImageFlags_UsageLoadStore: u32 = 512;
pub const DkImageFlags_UsagePresent: u32 = 1024;
pub const DkImageFlags_UsageRender: u32 = 256;
pub const DkColorMask_RGBA: u32 = 15;
pub const DkInvalidateFlags_Descriptors: u32 = 4;
pub const DkInvalidateFlags_Image: u32 = 1;
pub const DkInvalidateFlags_Shader: u32 = 2;
pub const DkPolygonFlag_All: u32 = 7;

pub type DkDebugFunc =
    Option<unsafe extern "C" fn(user: *mut c_void, context: *const c_char, result: DkResult, message: *const c_char)>;

pub type DkAllocFunc =
    Option<unsafe extern "C" fn(user: *mut c_void, alignment: usize, size: usize, out: *mut *mut c_void) -> DkResult>;

pub type DkFreeFunc = Option<unsafe extern "C" fn(user: *mut c_void, mem: *mut c_void)>;

pub type DkCmdBufAddMemFunc = Option<unsafe extern "C" fn(user: *mut c_void, cmdbuf: DkCmdBuf, min_req_size: usize)>;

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

#[repr(C)]
#[derive(Copy, Clone)]
pub union DkImageLayoutStride {
    pub pitchStride: u32,
    pub tileSize: DkTileSize,
}

impl core::fmt::Debug for DkImageLayoutStride {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DkImageLayoutStride")
    }
}

#[repr(C)]
#[derive(Copy, Clone)]
pub union DkBorderColor {
    pub value_f: f32,
    pub value_ui: u32,
    pub value_i: i32,
}

impl core::fmt::Debug for DkBorderColor {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DkBorderColor")
    }
}

#[repr(C, align(8))]
#[derive(Debug, Copy, Clone)]
pub struct DkFence {
    _storage: [u8; 64],
}

impl Default for DkFence {
    fn default() -> Self {
        Self { _storage: [0; 64] }
    }
}

#[repr(C, align(8))]
#[derive(Debug, Copy, Clone)]
pub struct DkShader {
    _storage: [u8; 128],
}

impl Default for DkShader {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

#[repr(C, align(8))]
#[derive(Debug, Copy, Clone)]
pub struct DkImageLayout {
    _storage: [u8; 128],
}

impl Default for DkImageLayout {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

#[repr(C, align(8))]
#[derive(Debug, Copy, Clone)]
pub struct DkImage {
    _storage: [u8; 128],
}

impl Default for DkImage {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

#[repr(C, align(4))]
#[derive(Debug, Copy, Clone, Default)]
pub struct DkImageDescriptor {
    _storage: [u8; 32],
}

#[repr(C, align(4))]
#[derive(Debug, Copy, Clone, Default)]
pub struct DkSamplerDescriptor {
    _storage: [u8; 32],
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkDeviceMaker {
    pub userData: *mut c_void,
    pub cbDebug: DkDebugFunc,
    pub cbAlloc: DkAllocFunc,
    pub cbFree: DkFreeFunc,
    pub flags: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkMemBlockMaker {
    pub device: DkDevice,
    pub size: u32,
    pub flags: u32,
    pub storage: *mut c_void,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkCmdBufMaker {
    pub device: DkDevice,
    pub userData: *mut c_void,
    pub cbAddMem: DkCmdBufAddMemFunc,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkQueueMaker {
    pub device: DkDevice,
    pub flags: u32,
    pub commandMemorySize: u32,
    pub flushThreshold: u32,
    pub perWarpScratchMemorySize: u32,
    pub maxConcurrentComputeJobs: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkShaderMaker {
    pub codeMem: DkMemBlock,
    pub control: *const c_void,
    pub codeOffset: u32,
    pub programId: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkImageLayoutMaker {
    pub device: DkDevice,
    pub type_: DkImageType,
    pub flags: u32,
    pub format: DkImageFormat,
    pub msMode: DkMsMode,
    pub dimensions: [u32; 3],
    pub mipLevels: u32,
    pub stride: DkImageLayoutStride,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkImageView {
    pub pImage: *const DkImage,
    pub type_: DkImageType,
    pub format: DkImageFormat,
    pub swizzle: [DkImageSwizzle; 4],
    pub dsSource: DkDsSource,
    pub layerOffset: u16,
    pub layerCount: u16,
    pub mipLevelOffset: u8,
    pub mipLevelCount: u8,
}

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

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkBufExtents {
    pub addr: DkGpuAddr,
    pub size: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkViewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub near: f32,
    pub far: f32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkScissor {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkColorWriteState {
    pub masks: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkVtxBufferState {
    pub stride: u32,
    pub divisor: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkImageRect {
    pub x: u32,
    pub y: u32,
    pub z: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkCopyBuf {
    pub addr: DkGpuAddr,
    pub rowLength: u32,
    pub imageHeight: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkSwapchainMaker {
    pub device: DkDevice,
    pub nativeWindow: *mut c_void,
    pub pImages: *const *const DkImage,
    pub numImages: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkRasterizerState {
    pub bits: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkMultisampleState {
    pub bits: u32,
    pub sampleLocations: [u32; 4],
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkColorState {
    pub bits: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkBlendState {
    pub bits: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkDepthStencilState {
    pub lo: u32,
    pub hi: u32,
}

#[repr(C)]
#[derive(Debug, Copy, Clone, Default)]
pub struct DkVtxAttribState {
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

impl DkDeviceMaker {
    pub fn defaults() -> Self {
        Self {
            userData: core::ptr::null_mut(),
            cbDebug: None,
            cbAlloc: None,
            cbFree: None,
            flags: DkDeviceFlags_DepthZeroToOne | DkDeviceFlags_OriginUpperLeft,
        }
    }
}

impl DkMemBlockMaker {
    pub fn defaults(device: DkDevice, size: u32) -> Self {
        Self {
            device,
            size,
            flags: DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached,
            storage: core::ptr::null_mut(),
        }
    }
}

impl DkCmdBufMaker {
    pub fn defaults(device: DkDevice) -> Self {
        Self {
            device,
            userData: core::ptr::null_mut(),
            cbAddMem: None,
        }
    }
}

impl DkQueueMaker {
    pub fn defaults(device: DkDevice) -> Self {
        Self {
            device,
            flags: DkQueueFlags_Graphics | DkQueueFlags_Compute | DkQueueFlags_MediumPrio | DkQueueFlags_EnableZcull,
            commandMemorySize: DK_QUEUE_MIN_CMDMEM_SIZE,
            flushThreshold: DK_QUEUE_MIN_CMDMEM_SIZE / 8,
            perWarpScratchMemorySize: 4 * DK_PER_WARP_SCRATCH_MEM_ALIGNMENT,
            maxConcurrentComputeJobs: DK_DEFAULT_MAX_COMPUTE_CONCURRENT_JOBS,
        }
    }
}

impl DkShaderMaker {
    pub fn defaults(code_mem: DkMemBlock, code_offset: u32) -> Self {
        Self {
            codeMem: code_mem,
            control: core::ptr::null(),
            codeOffset: code_offset,
            programId: 0,
        }
    }
}

impl DkImageLayoutMaker {
    pub fn defaults(device: DkDevice) -> Self {
        Self {
            device,
            type_: DkImageType::DkImageType_2D,
            flags: 0,
            format: DkImageFormat::DkImageFormat_None,
            msMode: DkMsMode::DkMsMode_1x,
            dimensions: [0; 3],
            mipLevels: 1,
            stride: DkImageLayoutStride { pitchStride: 0 },
        }
    }
}

impl DkImageView {
    pub fn defaults(image: *const DkImage) -> Self {
        Self {
            pImage: image,
            type_: DkImageType::DkImageType_None,
            format: DkImageFormat::DkImageFormat_None,
            swizzle: [
                DkImageSwizzle::DkImageSwizzle_Red,
                DkImageSwizzle::DkImageSwizzle_Green,
                DkImageSwizzle::DkImageSwizzle_Blue,
                DkImageSwizzle::DkImageSwizzle_Alpha,
            ],
            dsSource: DkDsSource::DkDsSource_Depth,
            layerOffset: 0,
            layerCount: 0,
            mipLevelOffset: 0,
            mipLevelCount: 0,
        }
    }
}

impl DkSwapchainMaker {
    pub fn defaults(
        device: DkDevice,
        native_window: *mut c_void,
        images: *const *const DkImage,
        num_images: u32,
    ) -> Self {
        Self {
            device,
            nativeWindow: native_window,
            pImages: images,
            numImages: num_images,
        }
    }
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

impl Default for DkColorState {
    fn default() -> Self {
        let mut s = Self { bits: 0 };
        s.set_blendEnableMask(0);
        s.set_logicOp(DkLogicOp::DkLogicOp_Copy);
        s.set_alphaCompareOp(DkCompareOp::DkCompareOp_Always);
        s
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

impl DkCopyBuf {
    pub fn from_texel_layout(
        format: wgpu_types::TextureFormat,
        layout: wgpu_types::TexelCopyBufferLayout,
        width: u32,
        height: u32,
        stencil_only: bool,
        addr: DkGpuAddr,
    ) -> Self {
        let (bw, bh) = format.block_dimensions();
        let aspect = if stencil_only {
            wgpu_types::TextureAspect::StencilOnly
        } else {
            wgpu_types::TextureAspect::All
        };
        let mem_block = u64::from(format.block_copy_size(Some(aspect)).unwrap_or(4));
        let row = layout
            .bytes_per_row
            .map_or_else(|| u64::from(width.div_ceil(bw)) * mem_block, u64::from);
        let rows = layout
            .rows_per_image
            .map_or_else(|| u64::from(height.div_ceil(bh)), u64::from);
        Self {
            addr,
            rowLength: row as u32,
            imageHeight: (row * rows) as u32,
        }
    }
}

unsafe extern "C" {
    pub fn dkCmdBufAddMemory(obj: DkCmdBuf, mem: DkMemBlock, offset: u32, size: u32);
    pub fn dkCmdBufBarrier(obj: DkCmdBuf, mode: DkBarrier, invalidateFlags: u32);
    pub fn dkCmdBufBindBlendStates(obj: DkCmdBuf, firstId: u32, states: *const DkBlendState, numStates: u32);
    pub fn dkCmdBufBindColorState(obj: DkCmdBuf, state: *const DkColorState);
    pub fn dkCmdBufBindColorWriteState(obj: DkCmdBuf, state: *const DkColorWriteState);
    pub fn dkCmdBufBindDepthStencilState(obj: DkCmdBuf, state: *const DkDepthStencilState);
    pub fn dkCmdBufBindIdxBuffer(obj: DkCmdBuf, format: DkIdxFormat, address: DkGpuAddr);
    pub fn dkCmdBufBindImageDescriptorSet(obj: DkCmdBuf, setAddr: DkGpuAddr, numDescriptors: u32);
    pub fn dkCmdBufBindImages(
        obj: DkCmdBuf,
        stage: DkStage,
        firstId: u32,
        handles: *const DkResHandle,
        numHandles: u32,
    );
    pub fn dkCmdBufBindMultisampleState(obj: DkCmdBuf, state: *const DkMultisampleState);
    pub fn dkCmdBufBindRasterizerState(obj: DkCmdBuf, state: *const DkRasterizerState);
    pub fn dkCmdBufBindRenderTargets(
        obj: DkCmdBuf,
        colorTargets: *const *const DkImageView,
        numColorTargets: u32,
        depthTarget: *const DkImageView,
    );
    pub fn dkCmdBufBindSamplerDescriptorSet(obj: DkCmdBuf, setAddr: DkGpuAddr, numDescriptors: u32);
    pub fn dkCmdBufBindShaders(obj: DkCmdBuf, stageMask: u32, shaders: *const *const DkShader, numShaders: u32);
    pub fn dkCmdBufBindStorageBuffers(
        obj: DkCmdBuf,
        stage: DkStage,
        firstId: u32,
        buffers: *const DkBufExtents,
        numBuffers: u32,
    );
    pub fn dkCmdBufBindTextures(
        obj: DkCmdBuf,
        stage: DkStage,
        firstId: u32,
        handles: *const DkResHandle,
        numHandles: u32,
    );
    pub fn dkCmdBufBindUniformBuffers(
        obj: DkCmdBuf,
        stage: DkStage,
        firstId: u32,
        buffers: *const DkBufExtents,
        numBuffers: u32,
    );
    pub fn dkCmdBufBindVtxAttribState(obj: DkCmdBuf, attribs: *const DkVtxAttribState, numAttribs: u32);
    pub fn dkCmdBufBindVtxBufferState(obj: DkCmdBuf, buffers: *const DkVtxBufferState, numBuffers: u32);
    pub fn dkCmdBufBindVtxBuffers(obj: DkCmdBuf, firstId: u32, buffers: *const DkBufExtents, numBuffers: u32);
    pub fn dkCmdBufClear(obj: DkCmdBuf);
    pub fn dkCmdBufClearColor(obj: DkCmdBuf, targetId: u32, clearMask: u32, clearData: *const c_void);
    pub fn dkCmdBufClearDepthStencil(
        obj: DkCmdBuf,
        clearDepth: bool,
        depthValue: f32,
        stencilMask: u8,
        stencilValue: u8,
    );
    pub fn dkCmdBufCopyBuffer(obj: DkCmdBuf, srcAddr: DkGpuAddr, dstAddr: DkGpuAddr, size: u32);
    pub fn dkCmdBufCopyBufferToImage(
        obj: DkCmdBuf,
        src: *const DkCopyBuf,
        dstView: *const DkImageView,
        dstRect: *const DkImageRect,
        flags: u32,
    );
    pub fn dkCmdBufCopyImage(
        obj: DkCmdBuf,
        srcView: *const DkImageView,
        srcRect: *const DkImageRect,
        dstView: *const DkImageView,
        dstRect: *const DkImageRect,
        flags: u32,
    );
    pub fn dkCmdBufCopyImageToBuffer(
        obj: DkCmdBuf,
        srcView: *const DkImageView,
        srcRect: *const DkImageRect,
        dst: *const DkCopyBuf,
        flags: u32,
    );
    pub fn dkCmdBufCreate(maker: *const DkCmdBufMaker) -> DkCmdBuf;
    pub fn dkCmdBufDestroy(obj: DkCmdBuf);
    pub fn dkCmdBufDispatchCompute(obj: DkCmdBuf, numGroupsX: u32, numGroupsY: u32, numGroupsZ: u32);
    pub fn dkCmdBufDispatchComputeIndirect(obj: DkCmdBuf, indirect: DkGpuAddr);
    pub fn dkCmdBufDraw(
        obj: DkCmdBuf,
        prim: DkPrimitive,
        vertexCount: u32,
        instanceCount: u32,
        firstVertex: u32,
        firstInstance: u32,
    );
    pub fn dkCmdBufDrawIndexed(
        obj: DkCmdBuf,
        prim: DkPrimitive,
        indexCount: u32,
        instanceCount: u32,
        firstIndex: u32,
        vertexOffset: i32,
        firstInstance: u32,
    );
    pub fn dkCmdBufDrawIndexedIndirect(obj: DkCmdBuf, prim: DkPrimitive, indirect: DkGpuAddr);
    pub fn dkCmdBufDrawIndirect(obj: DkCmdBuf, prim: DkPrimitive, indirect: DkGpuAddr);
    pub fn dkCmdBufFinishList(obj: DkCmdBuf) -> DkCmdList;
    pub fn dkCmdBufPushConstants(
        obj: DkCmdBuf,
        uboAddr: DkGpuAddr,
        uboSize: u32,
        offset: u32,
        size: u32,
        data: *const c_void,
    );
    pub fn dkCmdBufResolveImage(obj: DkCmdBuf, srcView: *const DkImageView, dstView: *const DkImageView);
    pub fn dkCmdBufSetBlendConst(obj: DkCmdBuf, red: f32, green: f32, blue: f32, alpha: f32);
    pub fn dkCmdBufSetDepthBias(obj: DkCmdBuf, constantFactor: f32, clamp: f32, slopeFactor: f32);
    pub fn dkCmdBufSetPrimitiveRestart(obj: DkCmdBuf, enable: bool, index: u32);
    pub fn dkCmdBufSetSampleMask(obj: DkCmdBuf, mask: u32);
    pub fn dkCmdBufSetScissors(obj: DkCmdBuf, firstId: u32, scissors: *const DkScissor, numScissors: u32);
    pub fn dkCmdBufSetStencil(obj: DkCmdBuf, face: DkFace, mask: u8, funcRef: u8, funcMask: u8);
    pub fn dkCmdBufSetViewports(obj: DkCmdBuf, firstId: u32, viewports: *const DkViewport, numViewports: u32);
    pub fn dkDeviceCreate(maker: *const DkDeviceMaker) -> DkDevice;
    pub fn dkDeviceDestroy(obj: DkDevice);
    pub fn dkFenceWait(obj: *mut DkFence, timeout_ns: i64) -> DkResult;
    pub fn dkImageDescriptorInitialize(
        obj: *mut DkImageDescriptor,
        view: *const DkImageView,
        usesLoadOrStore: bool,
        decayMS: bool,
    );
    pub fn dkImageInitialize(obj: *mut DkImage, layout: *const DkImageLayout, memBlock: DkMemBlock, offset: u32);
    pub fn dkImageLayoutGetAlignment(obj: *const DkImageLayout) -> u32;
    pub fn dkImageLayoutGetSize(obj: *const DkImageLayout) -> u64;
    pub fn dkImageLayoutInitialize(obj: *mut DkImageLayout, maker: *const DkImageLayoutMaker);
    pub fn dkMemBlockCreate(maker: *const DkMemBlockMaker) -> DkMemBlock;
    pub fn dkMemBlockDestroy(obj: DkMemBlock);
    pub fn dkMemBlockGetCpuAddr(obj: DkMemBlock) -> *mut c_void;
    pub fn dkMemBlockGetGpuAddr(obj: DkMemBlock) -> DkGpuAddr;
    pub fn dkQueueAcquireImage(obj: DkQueue, swapchain: DkSwapchain) -> ::core::ffi::c_int;
    pub fn dkQueueCreate(maker: *const DkQueueMaker) -> DkQueue;
    pub fn dkQueueDestroy(obj: DkQueue);
    pub fn dkQueueFlush(obj: DkQueue);
    pub fn dkQueueIsInErrorState(obj: DkQueue) -> bool;
    pub fn dkQueuePresentImage(obj: DkQueue, swapchain: DkSwapchain, imageSlot: ::core::ffi::c_int);
    pub fn dkQueueSignalFence(obj: DkQueue, fence: *mut DkFence, flush: bool);
    pub fn dkQueueSubmitCommands(obj: DkQueue, cmds: DkCmdList);
    pub fn dkQueueWaitIdle(obj: DkQueue);
    pub fn dkSamplerDescriptorInitialize(obj: *mut DkSamplerDescriptor, sampler: *const DkSampler);
    pub fn dkShaderInitialize(obj: *mut DkShader, maker: *const DkShaderMaker);
    pub fn dkShaderIsValid(obj: *const DkShader) -> bool;
    pub fn dkSwapchainCreate(maker: *const DkSwapchainMaker) -> DkSwapchain;
    pub fn dkSwapchainDestroy(obj: DkSwapchain);
    pub fn dkSwapchainSetSwapInterval(obj: DkSwapchain, interval: u32);
}

const _: () = assert!(core::mem::size_of::<DkBlendState>() == 4);
const _: () = assert!(core::mem::align_of::<DkBlendState>() == 4);
const _: () = assert!(core::mem::size_of::<DkBufExtents>() == 16);
const _: () = assert!(core::mem::align_of::<DkBufExtents>() == 8);
const _: () = assert!(core::mem::offset_of!(DkBufExtents, addr) == 0);
const _: () = assert!(core::mem::offset_of!(DkBufExtents, size) == 8);
const _: () = assert!(core::mem::size_of::<DkCmdBufMaker>() == 24);
const _: () = assert!(core::mem::align_of::<DkCmdBufMaker>() == 8);
const _: () = assert!(core::mem::offset_of!(DkCmdBufMaker, device) == 0);
const _: () = assert!(core::mem::offset_of!(DkCmdBufMaker, userData) == 8);
const _: () = assert!(core::mem::offset_of!(DkCmdBufMaker, cbAddMem) == 16);
const _: () = assert!(core::mem::size_of::<DkColorState>() == 4);
const _: () = assert!(core::mem::align_of::<DkColorState>() == 4);
const _: () = assert!(core::mem::size_of::<DkColorWriteState>() == 4);
const _: () = assert!(core::mem::align_of::<DkColorWriteState>() == 4);
const _: () = assert!(core::mem::offset_of!(DkColorWriteState, masks) == 0);
const _: () = assert!(core::mem::size_of::<DkCopyBuf>() == 16);
const _: () = assert!(core::mem::align_of::<DkCopyBuf>() == 8);
const _: () = assert!(core::mem::offset_of!(DkCopyBuf, addr) == 0);
const _: () = assert!(core::mem::offset_of!(DkCopyBuf, rowLength) == 8);
const _: () = assert!(core::mem::offset_of!(DkCopyBuf, imageHeight) == 12);
const _: () = assert!(core::mem::size_of::<DkDepthStencilState>() == 8);
const _: () = assert!(core::mem::align_of::<DkDepthStencilState>() == 4);
const _: () = assert!(core::mem::size_of::<DkDeviceMaker>() == 40);
const _: () = assert!(core::mem::align_of::<DkDeviceMaker>() == 8);
const _: () = assert!(core::mem::offset_of!(DkDeviceMaker, userData) == 0);
const _: () = assert!(core::mem::offset_of!(DkDeviceMaker, cbDebug) == 8);
const _: () = assert!(core::mem::offset_of!(DkDeviceMaker, cbAlloc) == 16);
const _: () = assert!(core::mem::offset_of!(DkDeviceMaker, cbFree) == 24);
const _: () = assert!(core::mem::offset_of!(DkDeviceMaker, flags) == 32);
const _: () = assert!(core::mem::size_of::<DkFence>() == 64);
const _: () = assert!(core::mem::align_of::<DkFence>() == 8);
const _: () = assert!(core::mem::size_of::<DkImage>() == 128);
const _: () = assert!(core::mem::align_of::<DkImage>() == 8);
const _: () = assert!(core::mem::size_of::<DkImageDescriptor>() == 32);
const _: () = assert!(core::mem::align_of::<DkImageDescriptor>() == 4);
const _: () = assert!(core::mem::size_of::<DkImageLayout>() == 128);
const _: () = assert!(core::mem::align_of::<DkImageLayout>() == 8);
const _: () = assert!(core::mem::size_of::<DkImageLayoutMaker>() == 48);
const _: () = assert!(core::mem::align_of::<DkImageLayoutMaker>() == 8);
const _: () = assert!(core::mem::offset_of!(DkImageLayoutMaker, device) == 0);
const _: () = assert!(core::mem::offset_of!(DkImageLayoutMaker, type_) == 8);
const _: () = assert!(core::mem::offset_of!(DkImageLayoutMaker, flags) == 12);
const _: () = assert!(core::mem::offset_of!(DkImageLayoutMaker, format) == 16);
const _: () = assert!(core::mem::offset_of!(DkImageLayoutMaker, msMode) == 20);
const _: () = assert!(core::mem::offset_of!(DkImageLayoutMaker, dimensions) == 24);
const _: () = assert!(core::mem::offset_of!(DkImageLayoutMaker, mipLevels) == 36);
const _: () = assert!(core::mem::offset_of!(DkImageLayoutMaker, stride) == 40);
const _: () = assert!(core::mem::size_of::<DkImageRect>() == 24);
const _: () = assert!(core::mem::align_of::<DkImageRect>() == 4);
const _: () = assert!(core::mem::offset_of!(DkImageRect, x) == 0);
const _: () = assert!(core::mem::offset_of!(DkImageRect, y) == 4);
const _: () = assert!(core::mem::offset_of!(DkImageRect, z) == 8);
const _: () = assert!(core::mem::offset_of!(DkImageRect, width) == 12);
const _: () = assert!(core::mem::offset_of!(DkImageRect, height) == 16);
const _: () = assert!(core::mem::offset_of!(DkImageRect, depth) == 20);
const _: () = assert!(core::mem::size_of::<DkImageView>() == 48);
const _: () = assert!(core::mem::align_of::<DkImageView>() == 8);
const _: () = assert!(core::mem::offset_of!(DkImageView, pImage) == 0);
const _: () = assert!(core::mem::offset_of!(DkImageView, type_) == 8);
const _: () = assert!(core::mem::offset_of!(DkImageView, format) == 12);
const _: () = assert!(core::mem::offset_of!(DkImageView, swizzle) == 16);
const _: () = assert!(core::mem::offset_of!(DkImageView, dsSource) == 32);
const _: () = assert!(core::mem::offset_of!(DkImageView, layerOffset) == 36);
const _: () = assert!(core::mem::offset_of!(DkImageView, layerCount) == 38);
const _: () = assert!(core::mem::offset_of!(DkImageView, mipLevelOffset) == 40);
const _: () = assert!(core::mem::offset_of!(DkImageView, mipLevelCount) == 41);
const _: () = assert!(core::mem::size_of::<DkMemBlockMaker>() == 24);
const _: () = assert!(core::mem::align_of::<DkMemBlockMaker>() == 8);
const _: () = assert!(core::mem::offset_of!(DkMemBlockMaker, device) == 0);
const _: () = assert!(core::mem::offset_of!(DkMemBlockMaker, size) == 8);
const _: () = assert!(core::mem::offset_of!(DkMemBlockMaker, flags) == 12);
const _: () = assert!(core::mem::offset_of!(DkMemBlockMaker, storage) == 16);
const _: () = assert!(core::mem::size_of::<DkMultisampleState>() == 20);
const _: () = assert!(core::mem::align_of::<DkMultisampleState>() == 4);
const _: () = assert!(core::mem::size_of::<DkQueueMaker>() == 32);
const _: () = assert!(core::mem::align_of::<DkQueueMaker>() == 8);
const _: () = assert!(core::mem::offset_of!(DkQueueMaker, device) == 0);
const _: () = assert!(core::mem::offset_of!(DkQueueMaker, flags) == 8);
const _: () = assert!(core::mem::offset_of!(DkQueueMaker, commandMemorySize) == 12);
const _: () = assert!(core::mem::offset_of!(DkQueueMaker, flushThreshold) == 16);
const _: () = assert!(core::mem::offset_of!(DkQueueMaker, perWarpScratchMemorySize) == 20);
const _: () = assert!(core::mem::offset_of!(DkQueueMaker, maxConcurrentComputeJobs) == 24);
const _: () = assert!(core::mem::size_of::<DkRasterizerState>() == 4);
const _: () = assert!(core::mem::align_of::<DkRasterizerState>() == 4);
const _: () = assert!(core::mem::size_of::<DkSampler>() == 72);
const _: () = assert!(core::mem::align_of::<DkSampler>() == 4);
const _: () = assert!(core::mem::offset_of!(DkSampler, minFilter) == 0);
const _: () = assert!(core::mem::offset_of!(DkSampler, magFilter) == 4);
const _: () = assert!(core::mem::offset_of!(DkSampler, mipFilter) == 8);
const _: () = assert!(core::mem::offset_of!(DkSampler, wrapMode) == 12);
const _: () = assert!(core::mem::offset_of!(DkSampler, lodClampMin) == 24);
const _: () = assert!(core::mem::offset_of!(DkSampler, lodClampMax) == 28);
const _: () = assert!(core::mem::offset_of!(DkSampler, lodBias) == 32);
const _: () = assert!(core::mem::offset_of!(DkSampler, lodSnap) == 36);
const _: () = assert!(core::mem::offset_of!(DkSampler, compareEnable) == 40);
const _: () = assert!(core::mem::offset_of!(DkSampler, compareOp) == 44);
const _: () = assert!(core::mem::offset_of!(DkSampler, borderColor) == 48);
const _: () = assert!(core::mem::offset_of!(DkSampler, maxAnisotropy) == 64);
const _: () = assert!(core::mem::offset_of!(DkSampler, reductionMode) == 68);
const _: () = assert!(core::mem::size_of::<DkSamplerDescriptor>() == 32);
const _: () = assert!(core::mem::align_of::<DkSamplerDescriptor>() == 4);
const _: () = assert!(core::mem::size_of::<DkScissor>() == 16);
const _: () = assert!(core::mem::align_of::<DkScissor>() == 4);
const _: () = assert!(core::mem::offset_of!(DkScissor, x) == 0);
const _: () = assert!(core::mem::offset_of!(DkScissor, y) == 4);
const _: () = assert!(core::mem::offset_of!(DkScissor, width) == 8);
const _: () = assert!(core::mem::offset_of!(DkScissor, height) == 12);
const _: () = assert!(core::mem::size_of::<DkShader>() == 128);
const _: () = assert!(core::mem::align_of::<DkShader>() == 8);
const _: () = assert!(core::mem::size_of::<DkShaderMaker>() == 24);
const _: () = assert!(core::mem::align_of::<DkShaderMaker>() == 8);
const _: () = assert!(core::mem::offset_of!(DkShaderMaker, codeMem) == 0);
const _: () = assert!(core::mem::offset_of!(DkShaderMaker, control) == 8);
const _: () = assert!(core::mem::offset_of!(DkShaderMaker, codeOffset) == 16);
const _: () = assert!(core::mem::offset_of!(DkShaderMaker, programId) == 20);
const _: () = assert!(core::mem::size_of::<DkSwapchainMaker>() == 32);
const _: () = assert!(core::mem::align_of::<DkSwapchainMaker>() == 8);
const _: () = assert!(core::mem::offset_of!(DkSwapchainMaker, device) == 0);
const _: () = assert!(core::mem::offset_of!(DkSwapchainMaker, nativeWindow) == 8);
const _: () = assert!(core::mem::offset_of!(DkSwapchainMaker, pImages) == 16);
const _: () = assert!(core::mem::offset_of!(DkSwapchainMaker, numImages) == 24);
const _: () = assert!(core::mem::size_of::<DkViewport>() == 24);
const _: () = assert!(core::mem::align_of::<DkViewport>() == 4);
const _: () = assert!(core::mem::offset_of!(DkViewport, x) == 0);
const _: () = assert!(core::mem::offset_of!(DkViewport, y) == 4);
const _: () = assert!(core::mem::offset_of!(DkViewport, width) == 8);
const _: () = assert!(core::mem::offset_of!(DkViewport, height) == 12);
const _: () = assert!(core::mem::offset_of!(DkViewport, near) == 16);
const _: () = assert!(core::mem::offset_of!(DkViewport, far) == 20);
const _: () = assert!(core::mem::size_of::<DkVtxAttribState>() == 4);
const _: () = assert!(core::mem::align_of::<DkVtxAttribState>() == 4);
const _: () = assert!(core::mem::size_of::<DkVtxBufferState>() == 8);
const _: () = assert!(core::mem::align_of::<DkVtxBufferState>() == 4);
const _: () = assert!(core::mem::offset_of!(DkVtxBufferState, stride) == 0);
const _: () = assert!(core::mem::offset_of!(DkVtxBufferState, divisor) == 4);
const _: () =
    assert!(core::mem::offset_of!(DkDepthStencilState, lo) == 0 && core::mem::offset_of!(DkDepthStencilState, hi) == 4);
const _: () = assert!(DkResult::DkResult_Success as u32 == 0);
const _: () = assert!(DkResult::DkResult_Fail as u32 == 1);
const _: () = assert!(DkResult::DkResult_Timeout as u32 == 2);
const _: () = assert!(DkResult::DkResult_OutOfMemory as u32 == 3);
const _: () = assert!(DkResult::DkResult_NotImplemented as u32 == 4);
const _: () = assert!(DkResult::DkResult_MisalignedSize as u32 == 5);
const _: () = assert!(DkResult::DkResult_MisalignedData as u32 == 6);
const _: () = assert!(DkResult::DkResult_BadInput as u32 == 7);
const _: () = assert!(DkResult::DkResult_BadFlags as u32 == 8);
const _: () = assert!(DkResult::DkResult_BadState as u32 == 9);
const _: () = assert!(DkStage::DkStage_Vertex as u32 == 0);
const _: () = assert!(DkStage::DkStage_TessCtrl as u32 == 1);
const _: () = assert!(DkStage::DkStage_TessEval as u32 == 2);
const _: () = assert!(DkStage::DkStage_Geometry as u32 == 3);
const _: () = assert!(DkStage::DkStage_Fragment as u32 == 4);
const _: () = assert!(DkStage::DkStage_Compute as u32 == 5);
const _: () = assert!(DkBarrier::DkBarrier_None as u32 == 0);
const _: () = assert!(DkBarrier::DkBarrier_Tiles as u32 == 1);
const _: () = assert!(DkBarrier::DkBarrier_Fragments as u32 == 2);
const _: () = assert!(DkBarrier::DkBarrier_Primitives as u32 == 3);
const _: () = assert!(DkBarrier::DkBarrier_Full as u32 == 4);
const _: () = assert!(DkImageType::DkImageType_None as u32 == 0);
const _: () = assert!(DkImageType::DkImageType_1D as u32 == 1);
const _: () = assert!(DkImageType::DkImageType_2D as u32 == 2);
const _: () = assert!(DkImageType::DkImageType_3D as u32 == 3);
const _: () = assert!(DkImageType::DkImageType_1DArray as u32 == 4);
const _: () = assert!(DkImageType::DkImageType_2DArray as u32 == 5);
const _: () = assert!(DkImageType::DkImageType_2DMS as u32 == 6);
const _: () = assert!(DkImageType::DkImageType_2DMSArray as u32 == 7);
const _: () = assert!(DkImageType::DkImageType_Rectangle as u32 == 8);
const _: () = assert!(DkImageType::DkImageType_Cubemap as u32 == 9);
const _: () = assert!(DkImageType::DkImageType_CubemapArray as u32 == 10);
const _: () = assert!(DkImageType::DkImageType_Buffer as u32 == 11);
const _: () = assert!(DkImageFormat::DkImageFormat_None as u32 == 0);
const _: () = assert!(DkImageFormat::DkImageFormat_R8_Unorm as u32 == 1);
const _: () = assert!(DkImageFormat::DkImageFormat_R8_Snorm as u32 == 2);
const _: () = assert!(DkImageFormat::DkImageFormat_R8_Uint as u32 == 3);
const _: () = assert!(DkImageFormat::DkImageFormat_R8_Sint as u32 == 4);
const _: () = assert!(DkImageFormat::DkImageFormat_R16_Float as u32 == 5);
const _: () = assert!(DkImageFormat::DkImageFormat_R16_Unorm as u32 == 6);
const _: () = assert!(DkImageFormat::DkImageFormat_R16_Snorm as u32 == 7);
const _: () = assert!(DkImageFormat::DkImageFormat_R16_Uint as u32 == 8);
const _: () = assert!(DkImageFormat::DkImageFormat_R16_Sint as u32 == 9);
const _: () = assert!(DkImageFormat::DkImageFormat_R32_Float as u32 == 10);
const _: () = assert!(DkImageFormat::DkImageFormat_R32_Uint as u32 == 11);
const _: () = assert!(DkImageFormat::DkImageFormat_R32_Sint as u32 == 12);
const _: () = assert!(DkImageFormat::DkImageFormat_RG8_Unorm as u32 == 13);
const _: () = assert!(DkImageFormat::DkImageFormat_RG8_Snorm as u32 == 14);
const _: () = assert!(DkImageFormat::DkImageFormat_RG8_Uint as u32 == 15);
const _: () = assert!(DkImageFormat::DkImageFormat_RG8_Sint as u32 == 16);
const _: () = assert!(DkImageFormat::DkImageFormat_RG16_Float as u32 == 17);
const _: () = assert!(DkImageFormat::DkImageFormat_RG16_Unorm as u32 == 18);
const _: () = assert!(DkImageFormat::DkImageFormat_RG16_Snorm as u32 == 19);
const _: () = assert!(DkImageFormat::DkImageFormat_RG16_Uint as u32 == 20);
const _: () = assert!(DkImageFormat::DkImageFormat_RG16_Sint as u32 == 21);
const _: () = assert!(DkImageFormat::DkImageFormat_RG32_Float as u32 == 22);
const _: () = assert!(DkImageFormat::DkImageFormat_RG32_Uint as u32 == 23);
const _: () = assert!(DkImageFormat::DkImageFormat_RG32_Sint as u32 == 24);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB32_Float as u32 == 25);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB32_Uint as u32 == 26);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB32_Sint as u32 == 27);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA8_Unorm as u32 == 28);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA8_Snorm as u32 == 29);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA8_Uint as u32 == 30);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA8_Sint as u32 == 31);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA16_Float as u32 == 32);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA16_Unorm as u32 == 33);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA16_Snorm as u32 == 34);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA16_Uint as u32 == 35);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA16_Sint as u32 == 36);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA32_Float as u32 == 37);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA32_Uint as u32 == 38);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA32_Sint as u32 == 39);
const _: () = assert!(DkImageFormat::DkImageFormat_S8 as u32 == 40);
const _: () = assert!(DkImageFormat::DkImageFormat_Z16 as u32 == 41);
const _: () = assert!(DkImageFormat::DkImageFormat_Z24X8 as u32 == 42);
const _: () = assert!(DkImageFormat::DkImageFormat_ZF32 as u32 == 43);
const _: () = assert!(DkImageFormat::DkImageFormat_Z24S8 as u32 == 44);
const _: () = assert!(DkImageFormat::DkImageFormat_ZF32_X24S8 as u32 == 45);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX8_Unorm_sRGB as u32 == 46);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA8_Unorm_sRGB as u32 == 47);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA4_Unorm as u32 == 48);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB5_Unorm as u32 == 49);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB5A1_Unorm as u32 == 50);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB565_Unorm as u32 == 51);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB10A2_Unorm as u32 == 52);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB10A2_Uint as u32 == 53);
const _: () = assert!(DkImageFormat::DkImageFormat_RG11B10_Float as u32 == 54);
const _: () = assert!(DkImageFormat::DkImageFormat_E5BGR9_Float as u32 == 55);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB_BC1 as u32 == 56);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_BC1 as u32 == 57);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_BC2 as u32 == 58);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_BC3 as u32 == 59);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB_BC1_sRGB as u32 == 60);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_BC1_sRGB as u32 == 61);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_BC2_sRGB as u32 == 62);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_BC3_sRGB as u32 == 63);
const _: () = assert!(DkImageFormat::DkImageFormat_R_BC4_Unorm as u32 == 64);
const _: () = assert!(DkImageFormat::DkImageFormat_R_BC4_Snorm as u32 == 65);
const _: () = assert!(DkImageFormat::DkImageFormat_RG_BC5_Unorm as u32 == 66);
const _: () = assert!(DkImageFormat::DkImageFormat_RG_BC5_Snorm as u32 == 67);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_BC7_Unorm as u32 == 68);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_BC7_Unorm_sRGB as u32 == 69);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_BC6H_SF16_Float as u32 == 70);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_BC6H_UF16_Float as u32 == 71);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX8_Unorm as u32 == 72);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX8_Snorm as u32 == 73);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX8_Uint as u32 == 74);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX8_Sint as u32 == 75);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX16_Float as u32 == 76);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX16_Unorm as u32 == 77);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX16_Snorm as u32 == 78);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX16_Uint as u32 == 79);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX16_Sint as u32 == 80);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX32_Float as u32 == 81);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX32_Uint as u32 == 82);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBX32_Sint as u32 == 83);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_4x4 as u32 == 84);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_5x4 as u32 == 85);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_5x5 as u32 == 86);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_6x5 as u32 == 87);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_6x6 as u32 == 88);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_8x5 as u32 == 89);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_8x6 as u32 == 90);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_8x8 as u32 == 91);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_10x5 as u32 == 92);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_10x6 as u32 == 93);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_10x8 as u32 == 94);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_10x10 as u32 == 95);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_12x10 as u32 == 96);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_12x12 as u32 == 97);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_4x4_sRGB as u32 == 98);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_5x4_sRGB as u32 == 99);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_5x5_sRGB as u32 == 100);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_6x5_sRGB as u32 == 101);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_6x6_sRGB as u32 == 102);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_8x5_sRGB as u32 == 103);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_8x6_sRGB as u32 == 104);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_8x8_sRGB as u32 == 105);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_10x5_sRGB as u32 == 106);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_10x6_sRGB as u32 == 107);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_10x8_sRGB as u32 == 108);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_10x10_sRGB as u32 == 109);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_12x10_sRGB as u32 == 110);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ASTC_12x12_sRGB as u32 == 111);
const _: () = assert!(DkImageFormat::DkImageFormat_BGR565_Unorm as u32 == 112);
const _: () = assert!(DkImageFormat::DkImageFormat_BGR5_Unorm as u32 == 113);
const _: () = assert!(DkImageFormat::DkImageFormat_BGR5A1_Unorm as u32 == 114);
const _: () = assert!(DkImageFormat::DkImageFormat_A5BGR5_Unorm as u32 == 115);
const _: () = assert!(DkImageFormat::DkImageFormat_BGRX8_Unorm as u32 == 116);
const _: () = assert!(DkImageFormat::DkImageFormat_BGRA8_Unorm as u32 == 117);
const _: () = assert!(DkImageFormat::DkImageFormat_BGRX8_Unorm_sRGB as u32 == 118);
const _: () = assert!(DkImageFormat::DkImageFormat_BGRA8_Unorm_sRGB as u32 == 119);
const _: () = assert!(DkImageFormat::DkImageFormat_R_ETC2_Unorm as u32 == 120);
const _: () = assert!(DkImageFormat::DkImageFormat_R_ETC2_Snorm as u32 == 121);
const _: () = assert!(DkImageFormat::DkImageFormat_RG_ETC2_Unorm as u32 == 122);
const _: () = assert!(DkImageFormat::DkImageFormat_RG_ETC2_Snorm as u32 == 123);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB_ETC2 as u32 == 124);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB_PTA_ETC2 as u32 == 125);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ETC2 as u32 == 126);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB_ETC2_sRGB as u32 == 127);
const _: () = assert!(DkImageFormat::DkImageFormat_RGB_PTA_ETC2_sRGB as u32 == 128);
const _: () = assert!(DkImageFormat::DkImageFormat_RGBA_ETC2_sRGB as u32 == 129);
const _: () = assert!(DkImageFormat::DkImageFormat_Count as u32 == 130);
const _: () = assert!(DkImageSwizzle::DkImageSwizzle_Zero as u32 == 0);
const _: () = assert!(DkImageSwizzle::DkImageSwizzle_One as u32 == 1);
const _: () = assert!(DkImageSwizzle::DkImageSwizzle_Red as u32 == 2);
const _: () = assert!(DkImageSwizzle::DkImageSwizzle_Green as u32 == 3);
const _: () = assert!(DkImageSwizzle::DkImageSwizzle_Blue as u32 == 4);
const _: () = assert!(DkImageSwizzle::DkImageSwizzle_Alpha as u32 == 5);
const _: () = assert!(DkMsMode::DkMsMode_1x as u32 == 0);
const _: () = assert!(DkMsMode::DkMsMode_2x as u32 == 1);
const _: () = assert!(DkMsMode::DkMsMode_4x as u32 == 2);
const _: () = assert!(DkMsMode::DkMsMode_8x as u32 == 3);
const _: () = assert!(DkDsSource::DkDsSource_Depth as u32 == 0);
const _: () = assert!(DkDsSource::DkDsSource_Stencil as u32 == 1);
const _: () = assert!(DkTileSize::DkTileSize_OneGob as u32 == 0);
const _: () = assert!(DkTileSize::DkTileSize_TwoGobs as u32 == 1);
const _: () = assert!(DkTileSize::DkTileSize_FourGobs as u32 == 2);
const _: () = assert!(DkTileSize::DkTileSize_EightGobs as u32 == 3);
const _: () = assert!(DkTileSize::DkTileSize_SixteenGobs as u32 == 4);
const _: () = assert!(DkTileSize::DkTileSize_ThirtyTwoGobs as u32 == 5);
const _: () = assert!(DkFilter::DkFilter_Nearest as u32 == 1);
const _: () = assert!(DkFilter::DkFilter_Linear as u32 == 2);
const _: () = assert!(DkMipFilter::DkMipFilter_None as u32 == 1);
const _: () = assert!(DkMipFilter::DkMipFilter_Nearest as u32 == 2);
const _: () = assert!(DkMipFilter::DkMipFilter_Linear as u32 == 3);
const _: () = assert!(DkWrapMode::DkWrapMode_Repeat as u32 == 0);
const _: () = assert!(DkWrapMode::DkWrapMode_MirroredRepeat as u32 == 1);
const _: () = assert!(DkWrapMode::DkWrapMode_ClampToEdge as u32 == 2);
const _: () = assert!(DkWrapMode::DkWrapMode_ClampToBorder as u32 == 3);
const _: () = assert!(DkWrapMode::DkWrapMode_Clamp as u32 == 4);
const _: () = assert!(DkWrapMode::DkWrapMode_MirrorClampToEdge as u32 == 5);
const _: () = assert!(DkWrapMode::DkWrapMode_MirrorClampToBorder as u32 == 6);
const _: () = assert!(DkWrapMode::DkWrapMode_MirrorClamp as u32 == 7);
const _: () = assert!(DkCompareOp::DkCompareOp_Never as u32 == 1);
const _: () = assert!(DkCompareOp::DkCompareOp_Less as u32 == 2);
const _: () = assert!(DkCompareOp::DkCompareOp_Equal as u32 == 3);
const _: () = assert!(DkCompareOp::DkCompareOp_Lequal as u32 == 4);
const _: () = assert!(DkCompareOp::DkCompareOp_Greater as u32 == 5);
const _: () = assert!(DkCompareOp::DkCompareOp_NotEqual as u32 == 6);
const _: () = assert!(DkCompareOp::DkCompareOp_Gequal as u32 == 7);
const _: () = assert!(DkCompareOp::DkCompareOp_Always as u32 == 8);
const _: () = assert!(DkSamplerReduction::DkSamplerReduction_WeightedAverage as u32 == 0);
const _: () = assert!(DkSamplerReduction::DkSamplerReduction_Min as u32 == 1);
const _: () = assert!(DkSamplerReduction::DkSamplerReduction_Max as u32 == 2);
const _: () = assert!(DkPolygonMode::DkPolygonMode_Point as u32 == 0);
const _: () = assert!(DkPolygonMode::DkPolygonMode_Line as u32 == 1);
const _: () = assert!(DkPolygonMode::DkPolygonMode_Fill as u32 == 2);
const _: () = assert!(DkFace::DkFace_None as u32 == 0);
const _: () = assert!(DkFace::DkFace_Front as u32 == 1);
const _: () = assert!(DkFace::DkFace_Back as u32 == 2);
const _: () = assert!(DkFace::DkFace_FrontAndBack as u32 == 3);
const _: () = assert!(DkFrontFace::DkFrontFace_CW as u32 == 0);
const _: () = assert!(DkFrontFace::DkFrontFace_CCW as u32 == 1);
const _: () = assert!(DkProvokingVertex::DkProvokingVertex_First as u32 == 0);
const _: () = assert!(DkProvokingVertex::DkProvokingVertex_Last as u32 == 1);
const _: () = assert!(DkCoverageModulation::DkCoverageModulation_None as u32 == 0);
const _: () = assert!(DkCoverageModulation::DkCoverageModulation_Rgb as u32 == 1);
const _: () = assert!(DkCoverageModulation::DkCoverageModulation_Alpha as u32 == 2);
const _: () = assert!(DkCoverageModulation::DkCoverageModulation_Rgba as u32 == 3);
const _: () = assert!(DkLogicOp::DkLogicOp_Clear as u32 == 0);
const _: () = assert!(DkLogicOp::DkLogicOp_And as u32 == 1);
const _: () = assert!(DkLogicOp::DkLogicOp_AndReverse as u32 == 2);
const _: () = assert!(DkLogicOp::DkLogicOp_Copy as u32 == 3);
const _: () = assert!(DkLogicOp::DkLogicOp_AndInverted as u32 == 4);
const _: () = assert!(DkLogicOp::DkLogicOp_NoOp as u32 == 5);
const _: () = assert!(DkLogicOp::DkLogicOp_Xor as u32 == 6);
const _: () = assert!(DkLogicOp::DkLogicOp_Or as u32 == 7);
const _: () = assert!(DkLogicOp::DkLogicOp_Nor as u32 == 8);
const _: () = assert!(DkLogicOp::DkLogicOp_Equivalent as u32 == 9);
const _: () = assert!(DkLogicOp::DkLogicOp_Invert as u32 == 10);
const _: () = assert!(DkLogicOp::DkLogicOp_OrReverse as u32 == 11);
const _: () = assert!(DkLogicOp::DkLogicOp_CopyInverted as u32 == 12);
const _: () = assert!(DkLogicOp::DkLogicOp_OrInverted as u32 == 13);
const _: () = assert!(DkLogicOp::DkLogicOp_Nand as u32 == 14);
const _: () = assert!(DkLogicOp::DkLogicOp_Set as u32 == 15);
const _: () = assert!(DkBlendOp::DkBlendOp_Add as u32 == 1);
const _: () = assert!(DkBlendOp::DkBlendOp_Sub as u32 == 2);
const _: () = assert!(DkBlendOp::DkBlendOp_RevSub as u32 == 3);
const _: () = assert!(DkBlendOp::DkBlendOp_Min as u32 == 4);
const _: () = assert!(DkBlendOp::DkBlendOp_Max as u32 == 5);
const _: () = assert!(DkBlendFactor::DkBlendFactor_Zero as u32 == 1);
const _: () = assert!(DkBlendFactor::DkBlendFactor_One as u32 == 2);
const _: () = assert!(DkBlendFactor::DkBlendFactor_SrcColor as u32 == 3);
const _: () = assert!(DkBlendFactor::DkBlendFactor_InvSrcColor as u32 == 4);
const _: () = assert!(DkBlendFactor::DkBlendFactor_SrcAlpha as u32 == 5);
const _: () = assert!(DkBlendFactor::DkBlendFactor_InvSrcAlpha as u32 == 6);
const _: () = assert!(DkBlendFactor::DkBlendFactor_DstAlpha as u32 == 7);
const _: () = assert!(DkBlendFactor::DkBlendFactor_InvDstAlpha as u32 == 8);
const _: () = assert!(DkBlendFactor::DkBlendFactor_DstColor as u32 == 9);
const _: () = assert!(DkBlendFactor::DkBlendFactor_InvDstColor as u32 == 10);
const _: () = assert!(DkBlendFactor::DkBlendFactor_SrcAlphaSaturate as u32 == 11);
const _: () = assert!(DkBlendFactor::DkBlendFactor_Src1Color as u32 == 16);
const _: () = assert!(DkBlendFactor::DkBlendFactor_InvSrc1Color as u32 == 17);
const _: () = assert!(DkBlendFactor::DkBlendFactor_Src1Alpha as u32 == 18);
const _: () = assert!(DkBlendFactor::DkBlendFactor_InvSrc1Alpha as u32 == 19);
const _: () = assert!(DkBlendFactor::DkBlendFactor_ConstColor as u32 == 33);
const _: () = assert!(DkBlendFactor::DkBlendFactor_InvConstColor as u32 == 34);
const _: () = assert!(DkBlendFactor::DkBlendFactor_ConstAlpha as u32 == 35);
const _: () = assert!(DkBlendFactor::DkBlendFactor_InvConstAlpha as u32 == 36);
const _: () = assert!(DkStencilOp::DkStencilOp_Keep as u32 == 1);
const _: () = assert!(DkStencilOp::DkStencilOp_Zero as u32 == 2);
const _: () = assert!(DkStencilOp::DkStencilOp_Replace as u32 == 3);
const _: () = assert!(DkStencilOp::DkStencilOp_Incr as u32 == 4);
const _: () = assert!(DkStencilOp::DkStencilOp_Decr as u32 == 5);
const _: () = assert!(DkStencilOp::DkStencilOp_Invert as u32 == 6);
const _: () = assert!(DkStencilOp::DkStencilOp_IncrWrap as u32 == 7);
const _: () = assert!(DkStencilOp::DkStencilOp_DecrWrap as u32 == 8);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_1x32 as u32 == 18);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_2x32 as u32 == 4);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_3x32 as u32 == 2);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_4x32 as u32 == 1);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_1x16 as u32 == 27);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_2x16 as u32 == 15);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_3x16 as u32 == 5);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_4x16 as u32 == 3);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_1x8 as u32 == 29);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_2x8 as u32 == 24);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_3x8 as u32 == 19);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_4x8 as u32 == 10);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_10_10_10_2 as u32 == 48);
const _: () = assert!(DkVtxAttribSize::DkVtxAttribSize_11_11_10 as u32 == 49);
const _: () = assert!(DkVtxAttribType::DkVtxAttribType_None as u32 == 0);
const _: () = assert!(DkVtxAttribType::DkVtxAttribType_Snorm as u32 == 1);
const _: () = assert!(DkVtxAttribType::DkVtxAttribType_Unorm as u32 == 2);
const _: () = assert!(DkVtxAttribType::DkVtxAttribType_Sint as u32 == 3);
const _: () = assert!(DkVtxAttribType::DkVtxAttribType_Uint as u32 == 4);
const _: () = assert!(DkVtxAttribType::DkVtxAttribType_Uscaled as u32 == 5);
const _: () = assert!(DkVtxAttribType::DkVtxAttribType_Sscaled as u32 == 6);
const _: () = assert!(DkVtxAttribType::DkVtxAttribType_Float as u32 == 7);
const _: () = assert!(DkPrimitive::DkPrimitive_Points as u32 == 0);
const _: () = assert!(DkPrimitive::DkPrimitive_Lines as u32 == 1);
const _: () = assert!(DkPrimitive::DkPrimitive_LineLoop as u32 == 2);
const _: () = assert!(DkPrimitive::DkPrimitive_LineStrip as u32 == 3);
const _: () = assert!(DkPrimitive::DkPrimitive_Triangles as u32 == 4);
const _: () = assert!(DkPrimitive::DkPrimitive_TriangleStrip as u32 == 5);
const _: () = assert!(DkPrimitive::DkPrimitive_TriangleFan as u32 == 6);
const _: () = assert!(DkPrimitive::DkPrimitive_Quads as u32 == 7);
const _: () = assert!(DkPrimitive::DkPrimitive_QuadStrip as u32 == 8);
const _: () = assert!(DkPrimitive::DkPrimitive_Polygon as u32 == 9);
const _: () = assert!(DkPrimitive::DkPrimitive_LinesAdjacency as u32 == 10);
const _: () = assert!(DkPrimitive::DkPrimitive_LineStripAdjacency as u32 == 11);
const _: () = assert!(DkPrimitive::DkPrimitive_TrianglesAdjacency as u32 == 12);
const _: () = assert!(DkPrimitive::DkPrimitive_TriangleStripAdjacency as u32 == 13);
const _: () = assert!(DkPrimitive::DkPrimitive_Patches as u32 == 14);
const _: () = assert!(DkIdxFormat::DkIdxFormat_Uint8 as u32 == 0);
const _: () = assert!(DkIdxFormat::DkIdxFormat_Uint16 as u32 == 1);
const _: () = assert!(DkIdxFormat::DkIdxFormat_Uint32 as u32 == 2);
