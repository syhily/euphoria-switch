use core::ffi::c_void;

use crate::deko3d::ffi::bindings::DK_DEFAULT_MAX_COMPUTE_CONCURRENT_JOBS;
use crate::deko3d::ffi::bindings::DK_PER_WARP_SCRATCH_MEM_ALIGNMENT;
use crate::deko3d::ffi::bindings::DK_QUEUE_MIN_CMDMEM_SIZE;
use crate::deko3d::ffi::bindings::DkBlendFactor;
use crate::deko3d::ffi::bindings::DkBlendOp;
use crate::deko3d::ffi::bindings::DkBlendState;
use crate::deko3d::ffi::bindings::DkCmdBufMaker;
use crate::deko3d::ffi::bindings::DkColorState;
use crate::deko3d::ffi::bindings::DkColorWriteState;
use crate::deko3d::ffi::bindings::DkCompareOp;
use crate::deko3d::ffi::bindings::DkCoverageModulation;
use crate::deko3d::ffi::bindings::DkDepthStencilState;
use crate::deko3d::ffi::bindings::DkDevice;
use crate::deko3d::ffi::bindings::DkDeviceFlags_DepthZeroToOne;
use crate::deko3d::ffi::bindings::DkDeviceFlags_OriginUpperLeft;
use crate::deko3d::ffi::bindings::DkDeviceMaker;
use crate::deko3d::ffi::bindings::DkDsSource;
use crate::deko3d::ffi::bindings::DkFace;
use crate::deko3d::ffi::bindings::DkFence;
use crate::deko3d::ffi::bindings::DkFilter;
use crate::deko3d::ffi::bindings::DkFrontFace;
use crate::deko3d::ffi::bindings::DkImage;
use crate::deko3d::ffi::bindings::DkImageDescriptor;
use crate::deko3d::ffi::bindings::DkImageFormat;
use crate::deko3d::ffi::bindings::DkImageLayout;
use crate::deko3d::ffi::bindings::DkImageLayoutMaker;
use crate::deko3d::ffi::bindings::DkImageLayoutMaker__bindgen_ty_1;
use crate::deko3d::ffi::bindings::DkImageSwizzle;
use crate::deko3d::ffi::bindings::DkImageType;
use crate::deko3d::ffi::bindings::DkImageView;
use crate::deko3d::ffi::bindings::DkLogicOp;
use crate::deko3d::ffi::bindings::DkMemBlock;
use crate::deko3d::ffi::bindings::DkMemBlockFlags_CpuUncached;
use crate::deko3d::ffi::bindings::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::bindings::DkMemBlockMaker;
use crate::deko3d::ffi::bindings::DkMipFilter;
use crate::deko3d::ffi::bindings::DkMsMode;
use crate::deko3d::ffi::bindings::DkMultisampleState;
use crate::deko3d::ffi::bindings::DkPolygonMode;
use crate::deko3d::ffi::bindings::DkProvokingVertex;
use crate::deko3d::ffi::bindings::DkQueueFlags_Compute;
use crate::deko3d::ffi::bindings::DkQueueFlags_EnableZcull;
use crate::deko3d::ffi::bindings::DkQueueFlags_Graphics;
use crate::deko3d::ffi::bindings::DkQueueFlags_MediumPrio;
use crate::deko3d::ffi::bindings::DkQueueMaker;
use crate::deko3d::ffi::bindings::DkRasterizerState;
use crate::deko3d::ffi::bindings::DkResHandle;
use crate::deko3d::ffi::bindings::DkSampler;
use crate::deko3d::ffi::bindings::DkSampler__bindgen_ty_1;
use crate::deko3d::ffi::bindings::DkSamplerDescriptor;
use crate::deko3d::ffi::bindings::DkSamplerReduction;
use crate::deko3d::ffi::bindings::DkShader;
use crate::deko3d::ffi::bindings::DkShaderMaker;
use crate::deko3d::ffi::bindings::DkStencilOp;
use crate::deko3d::ffi::bindings::DkSwapchainMaker;
use crate::deko3d::ffi::bindings::DkVtxAttribState;
use crate::deko3d::ffi::bindings::DkWrapMode;

pub const fn make_image_handle(id: u32) -> DkResHandle {
    id & ((1u32 << 20) - 1)
}

pub const fn make_texture_handle(image_id: u32, sampler_id: u32) -> DkResHandle {
    make_image_handle(image_id) | (sampler_id << 20)
}

impl Default for DkFence {
    fn default() -> Self {
        Self { _storage: [0; 64] }
    }
}

impl Default for DkShader {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

impl Default for DkImageLayout {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

impl Default for DkImage {
    fn default() -> Self {
        Self { _storage: [0; 128] }
    }
}

#[allow(clippy::derivable_impls)]
impl Default for DkImageDescriptor {
    fn default() -> Self {
        Self { _storage: [0; 32] }
    }
}

#[allow(clippy::derivable_impls)]
impl Default for DkSamplerDescriptor {
    fn default() -> Self {
        Self { _storage: [0; 32] }
    }
}

impl core::fmt::Debug for DkImageLayoutMaker__bindgen_ty_1 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DkImageLayoutMaker__bindgen_ty_1")
    }
}

impl core::fmt::Debug for DkSampler__bindgen_ty_1 {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.write_str("DkSampler__bindgen_ty_1")
    }
}

impl core::fmt::Debug for DkImageLayoutMaker {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DkImageLayoutMaker")
            .field("device", &self.device)
            .field("type_", &self.type_)
            .field("flags", &self.flags)
            .field("format", &self.format)
            .field("msMode", &self.msMode)
            .field("dimensions", &self.dimensions)
            .field("mipLevels", &self.mipLevels)
            .finish_non_exhaustive()
    }
}

impl core::fmt::Debug for DkSampler {
    fn fmt(&self, f: &mut core::fmt::Formatter<'_>) -> core::fmt::Result {
        f.debug_struct("DkSampler")
            .field("minFilter", &self.minFilter)
            .field("magFilter", &self.magFilter)
            .field("mipFilter", &self.mipFilter)
            .field("wrapMode", &self.wrapMode)
            .field("lodClampMin", &self.lodClampMin)
            .field("lodClampMax", &self.lodClampMax)
            .field("lodBias", &self.lodBias)
            .field("lodSnap", &self.lodSnap)
            .field("compareEnable", &self.compareEnable)
            .field("compareOp", &self.compareOp)
            .field("maxAnisotropy", &self.maxAnisotropy)
            .field("reductionMode", &self.reductionMode)
            .finish_non_exhaustive()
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
            __bindgen_anon_1: DkImageLayoutMaker__bindgen_ty_1 { pitchStride: 0 },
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
            borderColor: [DkSampler__bindgen_ty_1 { value_ui: 0 }; 4],
            maxAnisotropy: 1.0,
            reductionMode: DkSamplerReduction::DkSamplerReduction_WeightedAverage,
        }
    }
}

impl Default for DkColorWriteState {
    fn default() -> Self {
        Self { masks: u32::MAX }
    }
}

impl DkColorWriteState {
    pub fn set_mask(&mut self, id: u32, mask: u32) {
        self.masks = (self.masks & !(0xfu32 << (id * 4))) | ((mask & 0xf) << (id * 4));
    }
}

impl Default for DkRasterizerState {
    fn default() -> Self {
        // SAFETY: DkRasterizerState is a plain bitfield storage with no references or niches, so all-zero bytes are
        // valid.
        let mut s: Self = unsafe { core::mem::zeroed() };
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
        // SAFETY: DkMultisampleState is a plain bitfield storage with no references or niches, so all-zero bytes are
        // valid.
        let mut s: Self = unsafe { core::mem::zeroed() };
        s.sampleLocations = [0x8888_8888; 4];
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
        // SAFETY: DkColorState is a plain bitfield storage with no references or niches, so all-zero bytes are valid.
        let mut s: Self = unsafe { core::mem::zeroed() };
        s.set_blendEnableMask(0);
        s.set_logicOp(DkLogicOp::DkLogicOp_Copy);
        s.set_alphaCompareOp(DkCompareOp::DkCompareOp_Always);
        s
    }
}

impl DkColorState {
    pub fn set_blend_enabled(&mut self, id: u32, enabled: bool) {
        let mask = 1u32 << id;
        let current = self.blendEnableMask();
        self.set_blendEnableMask(if enabled { current | mask } else { current & !mask });
    }
}

impl Default for DkBlendState {
    fn default() -> Self {
        // SAFETY: DkBlendState is a plain bitfield storage with no references or niches, so all-zero bytes are valid.
        let mut s: Self = unsafe { core::mem::zeroed() };
        s.set_colorBlendOp(DkBlendOp::DkBlendOp_Add);
        s.set_srcColorBlendFactor(DkBlendFactor::DkBlendFactor_SrcAlpha);
        s.set_dstColorBlendFactor(DkBlendFactor::DkBlendFactor_InvSrcAlpha);
        s.set_alphaBlendOp(DkBlendOp::DkBlendOp_Add);
        s.set_srcAlphaBlendFactor(DkBlendFactor::DkBlendFactor_One);
        s.set_dstAlphaBlendFactor(DkBlendFactor::DkBlendFactor_Zero);
        s
    }
}

impl DkBlendState {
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

impl Default for DkDepthStencilState {
    fn default() -> Self {
        // SAFETY: DkDepthStencilState is a plain bitfield storage with no references or niches, so all-zero bytes are
        // valid.
        let mut s: Self = unsafe { core::mem::zeroed() };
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

impl Default for DkVtxAttribState {
    fn default() -> Self {
        // SAFETY: DkVtxAttribState is a plain bitfield storage with no references or niches, so all-zero bytes are
        // valid.
        unsafe { core::mem::zeroed() }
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
