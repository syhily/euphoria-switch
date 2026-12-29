use crate::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::DkMemBlockFlags_Image;

pub(crate) const PLACEHOLDER_MEM_FLAGS: u32 =
    DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached | DkMemBlockFlags_Image;
pub(crate) const QUEUE_SCRATCH_BYTES: u32 = 4096;
