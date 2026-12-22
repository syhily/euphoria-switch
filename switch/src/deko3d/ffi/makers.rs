#![allow(
    clippy::enum_variant_names,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]

use core::ffi::c_void;

use crate::deko3d::ffi::constants::DK_DEFAULT_MAX_COMPUTE_CONCURRENT_JOBS;
use crate::deko3d::ffi::constants::DK_PER_WARP_SCRATCH_MEM_ALIGNMENT;
use crate::deko3d::ffi::constants::DK_QUEUE_MIN_CMDMEM_SIZE;
use crate::deko3d::ffi::constants::DkDeviceFlags_DepthZeroToOne;
use crate::deko3d::ffi::constants::DkDeviceFlags_OriginUpperLeft;
use crate::deko3d::ffi::constants::DkMemBlockFlags_CpuUncached;
use crate::deko3d::ffi::constants::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::constants::DkQueueFlags_Compute;
use crate::deko3d::ffi::constants::DkQueueFlags_EnableZcull;
use crate::deko3d::ffi::constants::DkQueueFlags_Graphics;
use crate::deko3d::ffi::constants::DkQueueFlags_MediumPrio;
use crate::deko3d::ffi::enums::DkDsSource;
use crate::deko3d::ffi::enums::DkImageFormat;
use crate::deko3d::ffi::enums::DkImageSwizzle;
use crate::deko3d::ffi::enums::DkImageType;
use crate::deko3d::ffi::enums::DkMsMode;
use crate::deko3d::ffi::handles::DkImage;
use crate::deko3d::ffi::types::DkAllocFunc;
use crate::deko3d::ffi::types::DkCmdBufAddMemFunc;
use crate::deko3d::ffi::types::DkDebugFunc;
use crate::deko3d::ffi::types::DkDevice;
use crate::deko3d::ffi::types::DkFreeFunc;
use crate::deko3d::ffi::types::DkGpuAddr;
use crate::deko3d::ffi::types::DkImageLayoutStride;
use crate::deko3d::ffi::types::DkMemBlock;

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkDeviceMaker {
    pub userData: *mut c_void,
    pub cbDebug: DkDebugFunc,
    pub cbAlloc: DkAllocFunc,
    pub cbFree: DkFreeFunc,
    pub flags: u32,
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

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkMemBlockMaker {
    pub device: DkDevice,
    pub size: u32,
    pub flags: u32,
    pub storage: *mut c_void,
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

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkCmdBufMaker {
    pub device: DkDevice,
    pub userData: *mut c_void,
    pub cbAddMem: DkCmdBufAddMemFunc,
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

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkShaderMaker {
    pub codeMem: DkMemBlock,
    pub control: *const c_void,
    pub codeOffset: u32,
    pub programId: u32,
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

#[repr(C)]
#[derive(Debug, Copy, Clone)]
pub struct DkSwapchainMaker {
    pub device: DkDevice,
    pub nativeWindow: *mut c_void,
    pub pImages: *const *const DkImage,
    pub numImages: u32,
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
