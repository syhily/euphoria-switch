use crate::deko3d::CODE_MEMORY_SIZE;
use crate::deko3d::MAX_IMAGES;
use crate::deko3d::MAX_SAMPLERS;
use crate::deko3d::ZEROS_SIZE;
use crate::deko3d::align_up;
use crate::deko3d::budget::PLACEHOLDER_MEM_FLAGS;
use crate::deko3d::budget::queue_scratch_budget_from_manifest_dir;
use crate::deko3d::ffi::DK_MEMBLOCK_ALIGNMENT;
use crate::deko3d::ffi::DkImageDescriptor;
use crate::deko3d::ffi::DkMemBlockFlags_Code;
use crate::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::DkMemBlockFlags_ZeroFillInit;
use crate::deko3d::ffi::DkQueueFlags_Compute;
use crate::deko3d::ffi::DkQueueFlags_Graphics;
use crate::deko3d::ffi::DkQueueFlags_HighPrio;
use crate::deko3d::ffi::DkSamplerDescriptor;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OpenBlockKind {
    Zeros,
    Code,
    Images,
    Samplers,
    Ubo,
    Placeholder,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct OpenBlockSpec {
    pub kind: OpenBlockKind,
    pub size: u32,
    pub flags: u32,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OpenPlan {
    pub queue_flags: u32,
    pub queue_scratch_per_warp: u32,
    pub blocks: [OpenBlockSpec; 6],
}

pub fn build_open_plan(required_compute_scratch: u32) -> Result<OpenPlan, String> {
    let queue_scratch_per_warp = crate::deko3d::budget::select_queue_per_warp_scratch(&[required_compute_scratch]);
    if !crate::deko3d::budget::scratch_within_budget(required_compute_scratch, queue_scratch_per_warp) {
        return Err(format!(
            "compute shader scratch requirement {required_compute_scratch} exceeds supported queue budget"
        ));
    }
    let plain = DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached;
    let size_of_set = |n: u32, t: usize| align_up(n as u64 * t as u64, DK_MEMBLOCK_ALIGNMENT as u64) as u32;
    Ok(OpenPlan {
        queue_flags: DkQueueFlags_Graphics | DkQueueFlags_Compute | DkQueueFlags_HighPrio,
        queue_scratch_per_warp,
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
    })
}

pub fn open_plan_from_manifest_dir(dir: &str) -> Result<OpenPlan, String> {
    let queue_scratch = queue_scratch_budget_from_manifest_dir(dir)?;
    build_open_plan(queue_scratch)
}

pub fn default_romfs_open_plan() -> Result<OpenPlan, String> {
    open_plan_from_manifest_dir(&crate::deko3d::store::shader_root())
}

pub fn blocks_to_destroy_on_failure<T>(handles: &[Option<T>]) -> Vec<&T> {
    let mut out = Vec::new();
    for handle in handles.iter().rev() {
        if let Some(ref value) = *handle {
            out.push(value);
        }
    }
    out
}

pub fn block_at(plan: &OpenPlan, kind: OpenBlockKind) -> Option<&OpenBlockSpec> {
    plan.blocks.iter().find(|b| b.kind == kind)
}
