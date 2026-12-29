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
