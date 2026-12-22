use core::ffi::c_void;

use crate::deko3d::ffi::DK_DEFAULT_MAX_COMPUTE_CONCURRENT_JOBS;
use crate::deko3d::ffi::DK_PER_WARP_SCRATCH_MEM_ALIGNMENT;
use crate::deko3d::ffi::DK_QUEUE_MIN_CMDMEM_SIZE;
use crate::deko3d::ffi::DkCmdBufMaker;
use crate::deko3d::ffi::DkCompareOp;
use crate::deko3d::ffi::DkDevice;
use crate::deko3d::ffi::DkDeviceFlags_DepthZeroToOne;
use crate::deko3d::ffi::DkDeviceFlags_OriginUpperLeft;
use crate::deko3d::ffi::DkDeviceMaker;
use crate::deko3d::ffi::DkDsSource;
use crate::deko3d::ffi::DkFilter;
use crate::deko3d::ffi::DkImage;
use crate::deko3d::ffi::DkImageFormat;
use crate::deko3d::ffi::DkImageLayoutMaker;
use crate::deko3d::ffi::DkImageSwizzle;
use crate::deko3d::ffi::DkImageType;
use crate::deko3d::ffi::DkImageView;
use crate::deko3d::ffi::DkMemBlock;
use crate::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::DkMemBlockMaker;
use crate::deko3d::ffi::DkMipFilter;
use crate::deko3d::ffi::DkMsMode;
use crate::deko3d::ffi::DkQueueFlags_Compute;
use crate::deko3d::ffi::DkQueueFlags_EnableZcull;
use crate::deko3d::ffi::DkQueueFlags_Graphics;
use crate::deko3d::ffi::DkQueueFlags_MediumPrio;
use crate::deko3d::ffi::DkQueueMaker;
use crate::deko3d::ffi::DkSampler;
use crate::deko3d::ffi::DkSampler__bindgen_ty_1;
use crate::deko3d::ffi::DkSamplerReduction;
use crate::deko3d::ffi::DkShaderMaker;
use crate::deko3d::ffi::DkSwapchainMaker;
use crate::deko3d::ffi::DkWrapMode;

/// # Safety
/// `maker` must be a non-null pointer to a valid, writable `DkDeviceMaker`.
pub unsafe fn dkDeviceMakerDefaults(maker: *mut DkDeviceMaker) {
    (*maker).userData = core::ptr::null_mut();
    (*maker).cbDebug = None;
    (*maker).cbAlloc = None;
    (*maker).cbFree = None;
    (*maker).flags = DkDeviceFlags_DepthZeroToOne | DkDeviceFlags_OriginUpperLeft;
}

/// # Safety
/// `maker` must be a non-null pointer to a valid, writable `DkMemBlockMaker`.
pub unsafe fn dkMemBlockMakerDefaults(maker: *mut DkMemBlockMaker, device: DkDevice, size: u32) {
    (*maker).device = device;
    (*maker).size = size;
    (*maker).flags = DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached;
    (*maker).storage = core::ptr::null_mut();
}

/// # Safety
/// `maker` must be a non-null pointer to a valid, writable `DkCmdBufMaker`.
pub unsafe fn dkCmdBufMakerDefaults(maker: *mut DkCmdBufMaker, device: DkDevice) {
    (*maker).device = device;
    (*maker).userData = core::ptr::null_mut();
    (*maker).cbAddMem = None;
}

/// # Safety
/// `maker` must be a non-null pointer to a valid, writable `DkQueueMaker`.
pub unsafe fn dkQueueMakerDefaults(maker: *mut DkQueueMaker, device: DkDevice) {
    (*maker).device = device;
    (*maker).flags = DkQueueFlags_Graphics | DkQueueFlags_Compute | DkQueueFlags_MediumPrio | DkQueueFlags_EnableZcull;
    (*maker).commandMemorySize = DK_QUEUE_MIN_CMDMEM_SIZE;
    (*maker).flushThreshold = DK_QUEUE_MIN_CMDMEM_SIZE / 8;
    (*maker).perWarpScratchMemorySize = 4 * DK_PER_WARP_SCRATCH_MEM_ALIGNMENT;
    (*maker).maxConcurrentComputeJobs = DK_DEFAULT_MAX_COMPUTE_CONCURRENT_JOBS;
}

/// # Safety
/// `maker` must be a non-null pointer to a valid, writable `DkShaderMaker`.
pub unsafe fn dkShaderMakerDefaults(maker: *mut DkShaderMaker, codeMem: DkMemBlock, codeOffset: u32) {
    (*maker).codeMem = codeMem;
    (*maker).control = core::ptr::null();
    (*maker).codeOffset = codeOffset;
    (*maker).programId = 0;
}

/// # Safety
/// `maker` must be a non-null pointer to a valid, writable `DkImageLayoutMaker`.
pub unsafe fn dkImageLayoutMakerDefaults(maker: *mut DkImageLayoutMaker, device: DkDevice) {
    (*maker).device = device;
    (*maker).type_ = DkImageType::DkImageType_2D;
    (*maker).flags = 0;
    (*maker).format = DkImageFormat::DkImageFormat_None;
    (*maker).msMode = DkMsMode::DkMsMode_1x;
    (*maker).dimensions = [0; 3];
    (*maker).mipLevels = 1;
    (*maker).__bindgen_anon_1.pitchStride = 0;
}

/// # Safety
/// `obj` must be a non-null pointer to a valid, writable `DkImageView`.
/// `pImage` must be a non-null pointer to a readable, initialized `DkImage`.
pub unsafe fn dkImageViewDefaults(obj: *mut DkImageView, pImage: *const DkImage) {
    (*obj).pImage = pImage;
    (*obj).type_ = DkImageType::DkImageType_None;
    (*obj).format = DkImageFormat::DkImageFormat_None;
    (*obj).swizzle = [
        DkImageSwizzle::DkImageSwizzle_Red,
        DkImageSwizzle::DkImageSwizzle_Green,
        DkImageSwizzle::DkImageSwizzle_Blue,
        DkImageSwizzle::DkImageSwizzle_Alpha,
    ];
    (*obj).dsSource = DkDsSource::DkDsSource_Depth;
    (*obj).layerOffset = 0;
    (*obj).layerCount = 0;
    (*obj).mipLevelOffset = 0;
    (*obj).mipLevelCount = 0;
}

/// # Safety
/// `obj` must be a non-null pointer to a valid, writable `DkSampler`.
pub unsafe fn dkSamplerDefaults(obj: *mut DkSampler) {
    (*obj).minFilter = DkFilter::DkFilter_Nearest;
    (*obj).magFilter = DkFilter::DkFilter_Nearest;
    (*obj).mipFilter = DkMipFilter::DkMipFilter_None;
    (*obj).wrapMode = [DkWrapMode::DkWrapMode_Repeat; 3];
    (*obj).lodClampMin = 0.0;
    (*obj).lodClampMax = 1000.0;
    (*obj).lodBias = 0.0;
    (*obj).lodSnap = 0.0;
    (*obj).compareEnable = false;
    (*obj).compareOp = DkCompareOp::DkCompareOp_Less;
    (*obj).borderColor = [DkSampler__bindgen_ty_1 { value_ui: 0 }; 4];
    (*obj).maxAnisotropy = 1.0;
    (*obj).reductionMode = DkSamplerReduction::DkSamplerReduction_WeightedAverage;
}

/// # Safety
/// `maker` must be a non-null pointer to a valid, writable `DkSwapchainMaker`.
/// `nativeWindow` must be a non-null pointer to a valid, writable `c_void`.
pub unsafe fn dkSwapchainMakerDefaults(
    maker: *mut DkSwapchainMaker,
    device: DkDevice,
    nativeWindow: *mut c_void,
    pImages: *const *const DkImage,
    numImages: u32,
) {
    (*maker).device = device;
    (*maker).nativeWindow = nativeWindow;
    (*maker).pImages = pImages;
    (*maker).numImages = numImages;
}
