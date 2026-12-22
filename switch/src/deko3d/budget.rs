use crate::deko3d::dksh::parse_dksh;
use crate::deko3d::dksh::program_cost;
use crate::deko3d::ffi::DkMemBlockFlags_CpuCached;
use crate::deko3d::ffi::DkMemBlockFlags_CpuUncached;
use crate::deko3d::ffi::DkMemBlockFlags_GpuCached;
use crate::deko3d::ffi::DkMemBlockFlags_Image;

pub const PLACEHOLDER_MEM_FLAGS: u32 = DkMemBlockFlags_CpuUncached | DkMemBlockFlags_GpuCached | DkMemBlockFlags_Image;

pub fn memblock_has_cpu_access(flags: u32) -> bool {
    flags & (DkMemBlockFlags_CpuCached | DkMemBlockFlags_CpuUncached) != 0
}

pub const MIN_PER_WARP_SCRATCH_BYTES: u32 = 2048;
// deko3d gpu_compute.cpp fixes SetShaderLocalMemoryWindow at 16 MiB; Tegra X1 runs at most 128 warps across its 2 SMs.
pub const MAX_PER_WARP_SCRATCH_BYTES: u32 = 64 * 1024;
pub const PER_WARP_SCRATCH_ALIGNMENT: u32 = 512;
pub const DKSH_TYPE_COMPUTE: u32 = 5;

pub fn align_per_warp_scratch(bytes: u32) -> Option<u32> {
    let align = u64::from(PER_WARP_SCRATCH_ALIGNMENT);
    let rounded = (u64::from(bytes) + align - 1) & !(align - 1);
    u32::try_from(rounded).ok().filter(|&v| v <= MAX_PER_WARP_SCRATCH_BYTES)
}

pub fn select_queue_per_warp_scratch(required_per_shader: &[u32]) -> u32 {
    let max_needed = required_per_shader.iter().copied().max().unwrap_or(0);
    align_per_warp_scratch(max_needed)
        .unwrap_or(MIN_PER_WARP_SCRATCH_BYTES)
        .max(MIN_PER_WARP_SCRATCH_BYTES)
}

pub fn scratch_within_budget(per_warp_scratch_bytes: u32, budget_per_warp: u32) -> bool {
    budget_per_warp <= MAX_PER_WARP_SCRATCH_BYTES && per_warp_scratch_bytes <= budget_per_warp
}

pub fn max_compute_scratch_in_dksh_files<'a, I>(files: I) -> u32
where
    I: Iterator<Item = &'a [u8]>,
{
    let mut max_scratch = MIN_PER_WARP_SCRATCH_BYTES;
    for bytes in files {
        let Some(program_type) = bytes
            .get(24..28)
            .and_then(|s| <[u8; 4]>::try_from(s).ok())
            .map(u32::from_le_bytes)
        else {
            continue;
        };
        if program_type != DKSH_TYPE_COMPUTE {
            continue;
        }
        if let Ok(layout) = parse_dksh(bytes)
            && let Ok(cost) = program_cost(&layout, bytes)
        {
            max_scratch = max_scratch.max(cost.per_warp_scratch_bytes);
        }
    }
    max_scratch
}

pub fn queue_scratch_budget_from_manifest_dir(dir: &str) -> Result<u32, String> {
    let root = dir.trim_end_matches('/');
    let manifest = std::fs::read_to_string(format!("{root}/manifest.tsv"))
        .map_err(|e| format!("failed to read {root}/manifest.tsv for compute scratch sizing: {e}"))?;
    let mut buffers = Vec::new();
    for line in manifest.lines() {
        let mut parts = line.split('\t');
        if let (Some(_key), Some(name)) = (parts.next(), parts.next())
            && !name.is_empty()
            && !name.contains('/')
            && !name.contains('\\')
            && let Ok(bytes) = std::fs::read(format!("{root}/{name}"))
        {
            buffers.push(bytes);
        }
    }
    let needed = max_compute_scratch_in_dksh_files(buffers.iter().map(Vec::as_slice)).min(MAX_PER_WARP_SCRATCH_BYTES);
    Ok(select_queue_per_warp_scratch(&[needed]))
}
