#![allow(
    clippy::enum_variant_names,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]

use crate::deko3d::ffi::enums::DkBarrier;
use crate::deko3d::ffi::enums::DkBlendFactor;
use crate::deko3d::ffi::enums::DkBlendOp;
use crate::deko3d::ffi::enums::DkCompareOp;
use crate::deko3d::ffi::enums::DkCoverageModulation;
use crate::deko3d::ffi::enums::DkDsSource;
use crate::deko3d::ffi::enums::DkFace;
use crate::deko3d::ffi::enums::DkFilter;
use crate::deko3d::ffi::enums::DkFrontFace;
use crate::deko3d::ffi::enums::DkIdxFormat;
use crate::deko3d::ffi::enums::DkImageFormat;
use crate::deko3d::ffi::enums::DkImageSwizzle;
use crate::deko3d::ffi::enums::DkImageType;
use crate::deko3d::ffi::enums::DkLogicOp;
use crate::deko3d::ffi::enums::DkMipFilter;
use crate::deko3d::ffi::enums::DkMsMode;
use crate::deko3d::ffi::enums::DkPolygonMode;
use crate::deko3d::ffi::enums::DkPrimitive;
use crate::deko3d::ffi::enums::DkProvokingVertex;
use crate::deko3d::ffi::enums::DkResult;
use crate::deko3d::ffi::enums::DkSamplerReduction;
use crate::deko3d::ffi::enums::DkStage;
use crate::deko3d::ffi::enums::DkStencilOp;
use crate::deko3d::ffi::enums::DkTileSize;
use crate::deko3d::ffi::enums::DkVtxAttribSize;
use crate::deko3d::ffi::enums::DkVtxAttribType;
use crate::deko3d::ffi::enums::DkWrapMode;
use crate::deko3d::ffi::handles::DkFence;
use crate::deko3d::ffi::handles::DkImage;
use crate::deko3d::ffi::handles::DkImageDescriptor;
use crate::deko3d::ffi::handles::DkImageLayout;
use crate::deko3d::ffi::handles::DkSamplerDescriptor;
use crate::deko3d::ffi::handles::DkShader;
use crate::deko3d::ffi::makers::DkBufExtents;
use crate::deko3d::ffi::makers::DkCmdBufMaker;
use crate::deko3d::ffi::makers::DkCopyBuf;
use crate::deko3d::ffi::makers::DkDeviceMaker;
use crate::deko3d::ffi::makers::DkImageLayoutMaker;
use crate::deko3d::ffi::makers::DkImageRect;
use crate::deko3d::ffi::makers::DkImageView;
use crate::deko3d::ffi::makers::DkMemBlockMaker;
use crate::deko3d::ffi::makers::DkQueueMaker;
use crate::deko3d::ffi::makers::DkScissor;
use crate::deko3d::ffi::makers::DkShaderMaker;
use crate::deko3d::ffi::makers::DkSwapchainMaker;
use crate::deko3d::ffi::makers::DkViewport;
use crate::deko3d::ffi::makers::DkVtxBufferState;
use crate::deko3d::ffi::state::DkBlendState;
use crate::deko3d::ffi::state::DkColorState;
use crate::deko3d::ffi::state::DkColorWriteState;
use crate::deko3d::ffi::state::DkDepthStencilState;
use crate::deko3d::ffi::state::DkMultisampleState;
use crate::deko3d::ffi::state::DkRasterizerState;
use crate::deko3d::ffi::state::DkSampler;
use crate::deko3d::ffi::state::DkVtxAttribState;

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
