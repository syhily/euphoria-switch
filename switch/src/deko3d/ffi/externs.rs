#![allow(
    clippy::enum_variant_names,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]

use core::ffi::c_void;

use crate::deko3d::ffi::enums::DkBarrier;
use crate::deko3d::ffi::enums::DkFace;
use crate::deko3d::ffi::enums::DkIdxFormat;
use crate::deko3d::ffi::enums::DkPrimitive;
use crate::deko3d::ffi::enums::DkResult;
use crate::deko3d::ffi::enums::DkStage;
use crate::deko3d::ffi::handles::DkFence;
use crate::deko3d::ffi::handles::DkImage;
use crate::deko3d::ffi::handles::DkImageDescriptor;
use crate::deko3d::ffi::handles::DkImageLayout;
use crate::deko3d::ffi::handles::DkResHandle;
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
use crate::deko3d::ffi::types::DkCmdBuf;
use crate::deko3d::ffi::types::DkCmdList;
use crate::deko3d::ffi::types::DkDevice;
use crate::deko3d::ffi::types::DkGpuAddr;
use crate::deko3d::ffi::types::DkMemBlock;
use crate::deko3d::ffi::types::DkQueue;
use crate::deko3d::ffi::types::DkSwapchain;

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
