use crate::deko3d::CODE_MEMORY_SIZE;
use crate::deko3d::MAX_IMAGES;
use crate::deko3d::MAX_SAMPLERS;
use crate::deko3d::ZEROS_SIZE;
use crate::deko3d::align_up;
use crate::deko3d::ffi::DK_MEMBLOCK_ALIGNMENT;
use crate::deko3d::ffi::DkImageDescriptor;
use crate::deko3d::ffi::DkMemBlockFlags_Code;
use crate::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::DkMemBlockFlags_Image;
use crate::deko3d::ffi::DkMemBlockFlags_ZeroFillInit;
use crate::deko3d::ffi::DkQueueFlags_Compute;
use crate::deko3d::ffi::DkQueueFlags_Graphics;
use crate::deko3d::ffi::DkQueueFlags_MediumPrio;
use crate::deko3d::ffi::DkSamplerDescriptor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) enum OpenBlockKind {
    Zeros,
    Code,
    Images,
    Samplers,
    Ubo,
    Placeholder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub(crate) struct OpenBlockSpec {
    pub(crate) kind: OpenBlockKind,
    pub(crate) size: u32,
    pub(crate) flags: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub(crate) struct OpenPlan {
    pub(crate) queue_flags: u32,
    pub(crate) queue_scratch_per_warp: u32,
    pub(crate) blocks: [OpenBlockSpec; 6],
}

pub(crate) fn build_open_plan() -> OpenPlan {
    let plain = DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached;
    let size_of_set = |n: u32, t: usize| align_up(n as u64 * t as u64, DK_MEMBLOCK_ALIGNMENT as u64) as u32;
    OpenPlan {
        queue_flags: DkQueueFlags_Graphics | DkQueueFlags_Compute | DkQueueFlags_MediumPrio,
        queue_scratch_per_warp: QUEUE_SCRATCH_BYTES,
        blocks: [
            OpenBlockSpec {
                kind: OpenBlockKind::Zeros,
                size: ZEROS_SIZE,
                flags: plain | DkMemBlockFlags_ZeroFillInit,
            },
            OpenBlockSpec {
                kind: OpenBlockKind::Code,
                size: CODE_MEMORY_SIZE,
                flags: plain | DkMemBlockFlags_Code,
            },
            OpenBlockSpec {
                kind: OpenBlockKind::Images,
                size: size_of_set(MAX_IMAGES, core::mem::size_of::<DkImageDescriptor>()),
                flags: plain,
            },
            OpenBlockSpec {
                kind: OpenBlockKind::Samplers,
                size: size_of_set(MAX_SAMPLERS, core::mem::size_of::<DkSamplerDescriptor>()),
                flags: plain,
            },
            OpenBlockSpec {
                kind: OpenBlockKind::Ubo,
                size: DK_MEMBLOCK_ALIGNMENT,
                flags: plain,
            },
            OpenBlockSpec {
                kind: OpenBlockKind::Placeholder,
                size: DK_MEMBLOCK_ALIGNMENT,
                flags: PLACEHOLDER_MEM_FLAGS,
            },
        ],
    }
}

pub(crate) fn blocks_to_destroy_on_failure<T>(handles: &[Option<T>]) -> Vec<&T> {
    let mut out = Vec::new();
    for handle in handles.iter().rev() {
        if let Some(ref value) = *handle {
            out.push(value);
        }
    }
    out
}

pub(crate) const PLACEHOLDER_MEM_FLAGS: u32 =
    DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached | DkMemBlockFlags_Image;
pub(crate) const QUEUE_SCRATCH_BYTES: u32 = 4096;
