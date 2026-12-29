#![allow(non_camel_case_types, non_snake_case, non_upper_case_globals)]

use core::ffi::c_void;

pub type DkDevice = *mut c_void;
pub type DkMemBlock = *mut c_void;
pub type DkCmdBuf = *mut c_void;
pub type DkQueue = *mut c_void;
pub type DkSwapchain = *mut c_void;
pub type DkGpuAddr = u64;
pub type DkCmdList = usize;
pub type DkResHandle = u32;
pub type DkImageType = u32;
pub type DkImageFormat = u32;
pub type DkImageSwizzle = u32;
pub type DkDsSource = u32;
pub type DkMsMode = u32;
pub type DkFilter = u32;
pub type DkMipFilter = u32;
pub type DkWrapMode = u32;
pub type DkCompareOp = u32;
pub type DkSamplerReduction = u32;
pub type DkStage = u32;
pub type DkBarrier = u32;
pub type DkPrimitive = u32;

pub type DkDebugFunc =
    Option<unsafe extern "C" fn(*mut c_void, *const core::ffi::c_char, DkResult, *const core::ffi::c_char)>;
pub type DkAllocFunc = Option<unsafe extern "C" fn(*mut c_void, usize, usize, *mut *mut c_void) -> DkResult>;
pub type DkFreeFunc = Option<unsafe extern "C" fn(*mut c_void, *mut c_void)>;
pub type DkCmdBufAddMemFunc = Option<unsafe extern "C" fn(*mut c_void, DkCmdBuf, usize)>;

#[repr(C)]
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DkResult {
    Success = 0,
    Fail = 1,
    Timeout = 2,
    OutOfMemory = 3,
    NotImplemented = 4,
    MisalignedSize = 5,
    MisalignedData = 6,
    BadInput = 7,
    BadFlags = 8,
    BadState = 9,
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct DkFence {
    pub _storage: [u8; 64],
}

impl Default for DkFence {
    fn default() -> Self {
        Self { _storage: [0; 64] }
    }
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct DkShader {
    pub _storage: [u8; 128],
}

impl Default for DkShader {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct DkImageLayout {
    pub _storage: [u8; 128],
}

impl Default for DkImageLayout {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

#[repr(C, align(8))]
#[derive(Clone, Copy)]
pub struct DkImage {
    pub _storage: [u8; 128],
}

impl Default for DkImage {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

#[repr(C, align(4))]
#[derive(Clone, Copy, Default)]
pub struct DkImageDescriptor {
    pub _storage: [u8; 32],
}

#[repr(C, align(4))]
#[derive(Clone, Copy, Default)]
pub struct DkSamplerDescriptor {
    pub _storage: [u8; 32],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkDeviceMaker {
    pub userData: *mut c_void,
    pub cbDebug: DkDebugFunc,
    pub cbAlloc: DkAllocFunc,
    pub cbFree: DkFreeFunc,
    pub flags: u32,
}

impl Default for DkDeviceMaker {
    fn default() -> Self {
        Self {
            userData: core::ptr::null_mut(),
            cbDebug: None,
            cbAlloc: None,
            cbFree: None,
            flags: DkDeviceFlags_DepthZeroToOne | DkDeviceFlags_OriginUpperLeft,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkQueueMaker {
    pub device: DkDevice,
    pub flags: u32,
    pub commandMemorySize: u32,
    pub flushThreshold: u32,
    pub perWarpScratchMemorySize: u32,
    pub maxConcurrentComputeJobs: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkCmdBufMaker {
    pub device: DkDevice,
    pub userData: *mut c_void,
    pub cbAddMem: DkCmdBufAddMemFunc,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkMemBlockMaker {
    pub device: DkDevice,
    pub size: u32,
    pub flags: u32,
    pub storage: *mut c_void,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkShaderMaker {
    pub codeMem: DkMemBlock,
    pub control: *const c_void,
    pub codeOffset: u32,
    pub programId: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub union DkImageLayoutStride {
    pub pitchStride: u32,
    pub tileSize: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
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
#[derive(Clone, Copy)]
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

impl DkImageView {
    pub fn new(image: *const DkImage) -> Self {
        Self {
            pImage: image,
            type_: DkImageType_None,
            format: DkImageFormat_None,
            swizzle: [
                DkImageSwizzle_Red,
                DkImageSwizzle_Green,
                DkImageSwizzle_Blue,
                DkImageSwizzle_Alpha,
            ],
            dsSource: DkDsSource_Depth,
            layerOffset: 0,
            layerCount: 0,
            mipLevelOffset: 0,
            mipLevelCount: 0,
        }
    }
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkSwapchainMaker {
    pub device: DkDevice,
    pub nativeWindow: *mut c_void,
    pub pImages: *const *const DkImage,
    pub numImages: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkCopyBuf {
    pub addr: DkGpuAddr,
    pub rowLength: u32,
    pub imageHeight: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkImageRect {
    pub x: u32,
    pub y: u32,
    pub z: u32,
    pub width: u32,
    pub height: u32,
    pub depth: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkBufExtents {
    pub addr: DkGpuAddr,
    pub size: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkViewport {
    pub x: f32,
    pub y: f32,
    pub width: f32,
    pub height: f32,
    pub near: f32,
    pub far: f32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkScissor {
    pub x: u32,
    pub y: u32,
    pub width: u32,
    pub height: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkRasterizerState {
    pub bits: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkMultisampleState {
    pub bits: u32,
    pub sampleLocations: [u32; 4],
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkColorState {
    pub bits: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkColorWriteState {
    pub masks: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkDepthStencilState {
    pub lo: u32,
    pub hi: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkBlendState {
    pub bits: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkVtxAttribState {
    pub bits: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkVtxBufferState {
    pub stride: u32,
    pub divisor: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
pub struct DkBorderColor {
    pub value: u32,
}

#[repr(C)]
#[derive(Clone, Copy)]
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

pub const DK_MEMBLOCK_ALIGNMENT: u32 = 4096;
pub const DK_QUEUE_MIN_CMDMEM_SIZE: u32 = 65536;
pub const DK_PER_WARP_SCRATCH_MEM_ALIGNMENT: u32 = 512;
pub const DK_DEFAULT_MAX_COMPUTE_CONCURRENT_JOBS: u32 = 128;
pub const DK_SHADER_CODE_ALIGNMENT: u32 = 256;
pub const DK_SHADER_CODE_UNUSABLE_SIZE: u32 = 1024;
pub const DK_IMAGE_DESCRIPTOR_SIZE: usize = 32;
pub const DK_SAMPLER_DESCRIPTOR_SIZE: usize = 32;

pub const DkDeviceFlags_DepthZeroToOne: u32 = 0;
pub const DkDeviceFlags_OriginUpperLeft: u32 = 0;

pub const DkMemBlockFlags_CpuUncached: u32 = 1;
pub const DkMemBlockFlags_GpuCached: u32 = 8;
pub const DkMemBlockFlags_Code: u32 = 16;
pub const DkMemBlockFlags_Image: u32 = 32;

pub const DkQueueFlags_Graphics: u32 = 1;
pub const DkQueueFlags_Compute: u32 = 2;
pub const DkQueueFlags_MediumPrio: u32 = 0;
pub const DkQueueFlags_EnableZcull: u32 = 0;

pub const DkStageFlag_Vertex: u32 = 1 << 0;
pub const DkStageFlag_Fragment: u32 = 1 << 4;
#[cfg(feature = "gpu-probe")]
pub const DkStage_Compute: DkStage = 5;
#[cfg(feature = "gpu-probe")]
pub const DkImageFlags_UsageLoadStore: u32 = 1 << 9;
#[cfg(feature = "gpu-probe")]
pub const DkImageFormat_RGBA8_Uint: DkImageFormat = 30;

pub const DkStage_Vertex: DkStage = 0;
pub const DkStage_Fragment: DkStage = 4;

pub const DkImageType_2D: DkImageType = 2;
pub const DkImageType_None: DkImageType = 0;
pub const DkImageFormat_None: DkImageFormat = 0;
pub const DkImageFormat_RGBA8_Unorm: DkImageFormat = 28;
pub const DkImageFormat_BGRA8_Unorm: DkImageFormat = 117;

pub const DkImageSwizzle_Red: DkImageSwizzle = 2;
pub const DkImageSwizzle_Green: DkImageSwizzle = 3;
pub const DkImageSwizzle_Blue: DkImageSwizzle = 4;
pub const DkImageSwizzle_Alpha: DkImageSwizzle = 5;

pub const DkDsSource_Depth: DkDsSource = 0;
pub const DkMsMode_1x: DkMsMode = 0;

pub const DkImageFlags_PitchLinear: u32 = 1 << 0;
pub const DkImageFlags_HwCompression: u32 = 1 << 2;
pub const DkImageFlags_UsageRender: u32 = 1 << 8;
pub const DkImageFlags_UsagePresent: u32 = 1 << 10;

pub const DkFilter_Linear: DkFilter = 2;
pub const DkMipFilter_None: DkMipFilter = 1;
pub const DkWrapMode_ClampToEdge: DkWrapMode = 2;
pub const DkCompareOp_Always: DkCompareOp = 8;
pub const DkCompareOp_Less: DkCompareOp = 2;
pub const DkSamplerReduction_WeightedAverage: DkSamplerReduction = 0;

pub const DkColorMask_RGBA: u32 = 15;

pub const DkBarrier_None: DkBarrier = 0;
pub const DkBarrier_Full: DkBarrier = 4;
pub const DkInvalidateFlags_Image: u32 = 1 << 0;
pub const DkInvalidateFlags_Shader: u32 = 1 << 1;
pub const DkInvalidateFlags_Descriptors: u32 = 1 << 2;

pub const DkPrimitive_TriangleStrip: DkPrimitive = 5;

pub fn make_texture_handle(image_id: u32, sampler_id: u32) -> DkResHandle {
    (image_id & ((1u32 << 20) - 1)) | (sampler_id << 20)
}

pub fn rasterizer_state_no_cull() -> DkRasterizerState {
    DkRasterizerState { bits: 1617 }
}

pub fn multisample_state_default() -> DkMultisampleState {
    DkMultisampleState {
        bits: 1 << 7,
        sampleLocations: [0x8888_8888; 4],
    }
}

pub fn color_state() -> DkColorState {
    let logic_op_copy = 3u32 << 8;
    let compare_always = DkCompareOp_Always << 16;
    DkColorState {
        bits: logic_op_copy | compare_always,
    }
}

pub fn color_state_blended() -> DkColorState {
    let mut s = color_state();
    s.bits |= 1;
    s
}

pub fn color_write_state_all() -> DkColorWriteState {
    DkColorWriteState { masks: u32::MAX }
}

pub fn depth_stencil_state_disabled() -> DkDepthStencilState {
    let keep = 1u32;
    let replace = 3u32;
    let always = DkCompareOp_Always;
    DkDepthStencilState {
        lo: 0,
        hi: (keep & 0xf)
            | ((replace & 0xf) << 4)
            | ((keep & 0xf) << 8)
            | ((always & 0xf) << 12)
            | ((keep & 0xf) << 16)
            | ((replace & 0xf) << 20)
            | ((keep & 0xf) << 24)
            | ((always & 0xf) << 28),
    }
}

pub fn blend_state_premultiplied() -> DkBlendState {
    let add = 1u32;
    let one = 2u32;
    let inv_src_alpha = 6u32;
    DkBlendState {
        bits: (add & 7)
            | ((one & 63) << 3)
            | ((inv_src_alpha & 63) << 9)
            | ((add & 7) << 15)
            | ((one & 63) << 18)
            | ((inv_src_alpha & 63) << 24),
    }
}

impl Default for DkSampler {
    fn default() -> Self {
        Self {
            minFilter: DkFilter_Linear,
            magFilter: DkFilter_Linear,
            mipFilter: DkMipFilter_None,
            wrapMode: [DkWrapMode_ClampToEdge; 3],
            lodClampMin: 0.0,
            lodClampMax: 1000.0,
            lodBias: 0.0,
            lodSnap: 0.0,
            compareEnable: false,
            compareOp: DkCompareOp_Less,
            borderColor: [DkBorderColor { value: 0 }; 4],
            maxAnisotropy: 1.0,
            reductionMode: DkSamplerReduction_WeightedAverage,
        }
    }
}

const _: () = {
    assert!(core::mem::size_of::<DkFence>() == 64);
    assert!(core::mem::size_of::<DkShader>() == 128);
    assert!(core::mem::size_of::<DkImageLayout>() == 128);
    assert!(core::mem::size_of::<DkImage>() == 128);
    assert!(core::mem::size_of::<DkImageDescriptor>() == DK_IMAGE_DESCRIPTOR_SIZE);
    assert!(core::mem::size_of::<DkSamplerDescriptor>() == DK_SAMPLER_DESCRIPTOR_SIZE);
    assert!(core::mem::size_of::<DkDeviceMaker>() == 40);
    assert!(core::mem::size_of::<DkQueueMaker>() == 32);
    assert!(core::mem::size_of::<DkCmdBufMaker>() == 24);
    assert!(core::mem::size_of::<DkMemBlockMaker>() == 24);
    assert!(core::mem::size_of::<DkShaderMaker>() == 24);
    assert!(core::mem::size_of::<DkImageLayoutMaker>() == 48);
    assert!(core::mem::size_of::<DkImageView>() == 48);
    assert!(core::mem::size_of::<DkSwapchainMaker>() == 32);
    assert!(core::mem::size_of::<DkCopyBuf>() == 16);
    assert!(core::mem::size_of::<DkImageRect>() == 24);
    assert!(core::mem::size_of::<DkViewport>() == 24);
    assert!(core::mem::size_of::<DkScissor>() == 16);
    assert!(core::mem::size_of::<DkSampler>() == 72);
    assert!(core::mem::size_of::<DkBlendState>() == 4);
    assert!(core::mem::size_of::<DkColorState>() == 4);
    assert!(core::mem::size_of::<DkColorWriteState>() == 4);
    assert!(core::mem::size_of::<DkDepthStencilState>() == 8);
    assert!(core::mem::size_of::<DkMultisampleState>() == 20);
    assert!(core::mem::size_of::<DkRasterizerState>() == 4);
    assert!(core::mem::size_of::<DkVtxAttribState>() == 4);
    assert!(core::mem::size_of::<DkVtxBufferState>() == 8);
};

unsafe extern "C" {
    pub fn dkDeviceCreate(maker: *const DkDeviceMaker) -> DkDevice;
    pub fn dkDeviceDestroy(device: DkDevice);

    pub fn dkQueueCreate(maker: *const DkQueueMaker) -> DkQueue;
    pub fn dkQueueDestroy(queue: DkQueue);
    pub fn dkQueueIsInErrorState(queue: DkQueue) -> bool;
    pub fn dkQueueSubmitCommands(queue: DkQueue, cmds: DkCmdList);
    pub fn dkQueueFlush(queue: DkQueue);
    pub fn dkQueueWaitIdle(queue: DkQueue);
    pub fn dkQueueSignalFence(queue: DkQueue, fence: *mut DkFence, flush: bool);
    pub fn dkQueueAcquireImage(queue: DkQueue, swapchain: DkSwapchain) -> i32;
    pub fn dkQueuePresentImage(queue: DkQueue, swapchain: DkSwapchain, image_slot: i32);

    pub fn dkFenceWait(fence: *mut DkFence, timeout_ns: i64) -> DkResult;

    pub fn dkMemBlockCreate(maker: *const DkMemBlockMaker) -> DkMemBlock;
    pub fn dkMemBlockDestroy(mem: DkMemBlock);
    pub fn dkMemBlockGetCpuAddr(mem: DkMemBlock) -> *mut c_void;
    pub fn dkMemBlockGetGpuAddr(mem: DkMemBlock) -> DkGpuAddr;

    pub fn dkCmdBufCreate(maker: *const DkCmdBufMaker) -> DkCmdBuf;
    pub fn dkCmdBufDestroy(cmdbuf: DkCmdBuf);
    pub fn dkCmdBufAddMemory(cmdbuf: DkCmdBuf, mem: DkMemBlock, offset: u32, size: u32);
    pub fn dkCmdBufClear(cmdbuf: DkCmdBuf);
    pub fn dkCmdBufFinishList(cmdbuf: DkCmdBuf) -> DkCmdList;
    pub fn dkCmdBufBarrier(cmdbuf: DkCmdBuf, mode: DkBarrier, invalidate_flags: u32);
    pub fn dkCmdBufBindShaders(cmdbuf: DkCmdBuf, stage_mask: u32, shaders: *const *const DkShader, num_shaders: u32);
    pub fn dkCmdBufBindRenderTargets(
        cmdbuf: DkCmdBuf,
        color_targets: *const *const DkImageView,
        num_color_targets: u32,
        depth_target: *const DkImageView,
    );
    pub fn dkCmdBufBindRasterizerState(cmdbuf: DkCmdBuf, state: *const DkRasterizerState);
    pub fn dkCmdBufBindMultisampleState(cmdbuf: DkCmdBuf, state: *const DkMultisampleState);
    pub fn dkCmdBufBindColorState(cmdbuf: DkCmdBuf, state: *const DkColorState);
    pub fn dkCmdBufBindColorWriteState(cmdbuf: DkCmdBuf, state: *const DkColorWriteState);
    pub fn dkCmdBufBindBlendStates(cmdbuf: DkCmdBuf, first_id: u32, states: *const DkBlendState, num_states: u32);
    pub fn dkCmdBufBindDepthStencilState(cmdbuf: DkCmdBuf, state: *const DkDepthStencilState);
    pub fn dkCmdBufBindVtxAttribState(cmdbuf: DkCmdBuf, attribs: *const DkVtxAttribState, num_attribs: u32);
    pub fn dkCmdBufBindVtxBufferState(cmdbuf: DkCmdBuf, states: *const DkVtxBufferState, num_buffers: u32);
    pub fn dkCmdBufSetViewports(cmdbuf: DkCmdBuf, first_id: u32, viewports: *const DkViewport, num_viewports: u32);
    pub fn dkCmdBufSetScissors(cmdbuf: DkCmdBuf, first_id: u32, scissors: *const DkScissor, num_scissors: u32);
    pub fn dkCmdBufClearColor(cmdbuf: DkCmdBuf, target_id: u32, clear_mask: u32, clear_data: *const c_void);
    pub fn dkCmdBufCopyBufferToImage(
        cmdbuf: DkCmdBuf,
        src: *const DkCopyBuf,
        dst_view: *const DkImageView,
        dst_rect: *const DkImageRect,
        flags: u32,
    );
    #[cfg(feature = "gpu-probe")]
    pub fn dkCmdBufCopyImageToBuffer(
        cmdbuf: DkCmdBuf,
        view: *const DkImageView,
        rect: *const DkImageRect,
        dst: *const DkCopyBuf,
        flags: u32,
    );
    #[cfg(feature = "gpu-probe")]
    pub fn dkCmdBufBindUniformBuffers(
        cmdbuf: DkCmdBuf,
        stage: DkStage,
        first: u32,
        buffers: *const DkBufExtents,
        count: u32,
    );
    #[cfg(feature = "gpu-probe")]
    pub fn dkCmdBufBindStorageBuffers(
        cmdbuf: DkCmdBuf,
        stage: DkStage,
        first: u32,
        buffers: *const DkBufExtents,
        count: u32,
    );
    #[cfg(feature = "gpu-probe")]
    pub fn dkCmdBufBindImages(cmdbuf: DkCmdBuf, stage: DkStage, first: u32, handles: *const DkResHandle, count: u32);
    #[cfg(feature = "gpu-probe")]
    pub fn dkCmdBufDispatchCompute(cmdbuf: DkCmdBuf, x: u32, y: u32, z: u32);
    pub fn dkCmdBufBindImageDescriptorSet(cmdbuf: DkCmdBuf, set_addr: DkGpuAddr, num_descriptors: u32);
    pub fn dkCmdBufBindSamplerDescriptorSet(cmdbuf: DkCmdBuf, set_addr: DkGpuAddr, num_descriptors: u32);
    pub fn dkCmdBufBindTextures(
        cmdbuf: DkCmdBuf,
        stage: DkStage,
        first_id: u32,
        handles: *const DkResHandle,
        num_handles: u32,
    );
    pub fn dkCmdBufDraw(
        cmdbuf: DkCmdBuf,
        prim: DkPrimitive,
        vertex_count: u32,
        instance_count: u32,
        first_vertex: u32,
        first_instance: u32,
    );

    pub fn dkShaderInitialize(shader: *mut DkShader, maker: *const DkShaderMaker);
    pub fn dkShaderIsValid(shader: *const DkShader) -> bool;

    pub fn dkImageLayoutInitialize(layout: *mut DkImageLayout, maker: *const DkImageLayoutMaker);
    pub fn dkImageLayoutGetSize(layout: *const DkImageLayout) -> u64;
    pub fn dkImageLayoutGetAlignment(layout: *const DkImageLayout) -> u32;
    pub fn dkImageInitialize(image: *mut DkImage, layout: *const DkImageLayout, mem: DkMemBlock, offset: u32);

    pub fn dkImageDescriptorInitialize(
        desc: *mut DkImageDescriptor,
        view: *const DkImageView,
        load_store: bool,
        decay_ms: bool,
    );
    pub fn dkSamplerDescriptorInitialize(desc: *mut DkSamplerDescriptor, sampler: *const DkSampler);

    pub fn dkSwapchainCreate(maker: *const DkSwapchainMaker) -> DkSwapchain;
    pub fn dkSwapchainDestroy(swapchain: DkSwapchain);
    pub fn dkSwapchainSetSwapInterval(swapchain: DkSwapchain, interval: u32);
}
