#![allow(
    clippy::enum_variant_names,
    non_camel_case_types,
    non_snake_case,
    non_upper_case_globals
)]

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
